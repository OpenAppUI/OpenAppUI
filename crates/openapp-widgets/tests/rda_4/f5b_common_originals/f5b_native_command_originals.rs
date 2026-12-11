//! Existing native commands must observe the same inherited paragraph context.
use super::*;
use openapp_text::{FormatState, RunFormat, RunStyleField, SpanValue, StyledTextModel as _};
fn command_document(in_cell: bool) -> RichDocModel {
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
        .with_color(Some(Color::rgb(111, 22, 155)));
    let id = d.create_paragraph_style(value).unwrap();
    let address = if in_cell { cell(&d, 0) } else { body(&d, 0, 0) };
    assert!(d.bind_paragraph_style(point(address), Some(&id)).unwrap());
    d
}
#[test]
fn body_command_readback_observes_the_original_paragraph_character_defaults() {
    let d = command_document(false);
    assert!(
        !d.paragraph(0).text().style_at(BytePos(0)).bold,
        "original stored run remains neutral"
    );
    assert_eq!(
        d.span_run_format(at(0, 0), at(0, 6), RunFormat::Bold),
        Some(FormatState::On),
        "existing native flag vote must read effective paragraph defaults"
    );
    assert_eq!(
        d.span_run_color(at(0, 0), at(0, 6)),
        SpanValue::Uniform(Some(Color::rgb(111, 22, 155)))
    );
}
#[test]
fn body_existing_set_flag_authors_explicit_off_above_inherited_paragraph_on() {
    let mut d = command_document(false);
    let revision = d.version();
    d.set_run_format(at(0, 0), at(0, 6), RunFormat::Bold, false);
    let p = d.paragraph(0);
    let run = p.text().style_at(BytePos(0));
    assert!(
        !p.formatting().effective_run(p.props(), run).bold,
        "native explicit Off must suppress inherited paragraph On"
    );
    assert!(run.direct.contains(RunStyleField::Bold));
    assert!(d.version() > revision);
    let revision = d.version();
    d.set_run_format(at(0, 0), at(0, 6), RunFormat::Bold, false);
    assert_eq!(d.version(), revision);
}
#[test]
fn cell_existing_flag_vote_observes_the_same_paragraph_character_defaults() {
    let d = command_document(true);
    let styles = d.cell_run_styles(0, openapp_model::CellAddr::new(0, 0), 0, 6);
    assert_eq!(
        styles.len(),
        1,
        "actual original native cell text-run projection exists"
    );
    assert!(
        styles.iter().all(|style| style.bold),
        "native cell flag vote must read effective paragraph defaults"
    );
}
#[test]
fn cell_existing_set_flag_authors_explicit_off_without_losing_outer_properties() {
    let mut d = command_document(true);
    let props = d.block(0).as_table().unwrap().cell_or_default(0, 0).props;
    let _ = d.set_cell_run_format(
        0,
        openapp_model::CellAddr::new(0, 0),
        0,
        6,
        RunFormat::Bold,
        false,
    );
    let c = d.block(0).as_table().unwrap().cell_or_default(0, 0);
    let p = &c.paras[0];
    let run = p.text.style_at(BytePos(0));
    assert!(
        !p.formatting.effective_run(p.props, run).bold,
        "native cell explicit Off must suppress inherited paragraph On"
    );
    assert!(run.direct.contains(RunStyleField::Bold));
    assert_eq!(c.props, props);
}
#[test]
fn existing_valued_clear_suppresses_paragraph_default_without_erasing_its_binding() {
    let mut d = command_document(false);
    let id = d
        .paragraph(0)
        .formatting()
        .named_style
        .as_ref()
        .unwrap()
        .id()
        .clone();
    d.set_run_color(at(0, 0), at(0, 6), None);
    let p = d.paragraph(0);
    let run = p.text().style_at(BytePos(0));
    assert_eq!(
        p.formatting().effective_run(p.props(), run).color,
        None,
        "native explicit valued clear must suppress inherited paragraph color"
    );
    assert!(run.direct.contains(RunStyleField::Color));
    assert_eq!(p.formatting().named_style.as_ref().unwrap().id(), &id);
}
#[test]
fn collapsed_native_toolbar_reads_effective_flags_and_color_from_its_actual_paragraph() {
    crate::common::on_main(|| {
        let area =
            openapp_widgets::rich_doc_area_shared(SharedRichDocModel::new(command_document(false)));
        let handle = area.handle();
        let h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        let tree = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.role() == accesskit::Role::TextRun && n.bounds().is_some()),
            "actual original native glyph geometry exists"
        );
        let format = handle.caret_format();
        assert_eq!(
            format.bold,
            FormatState::On,
            "collapsed toolbar must read the same paragraph character defaults as native paint"
        );
        assert_eq!(format.color, Some(Color::rgb(111, 22, 155)));
    });
}

#[test]
fn collapsed_native_cell_toolbar_reads_the_same_effective_boundary_style_as_its_glyphs() {
    crate::common::on_main(|| {
        let mut d = command_document(true);
        d.push_paragraph("parked", RichStyle::plain());
        let model = SharedRichDocModel::new(d);
        let area = openapp_widgets::rich_doc_area_shared(model);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        let tree = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let bounds = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Cell)
            .unwrap()
            .1
            .bounds()
            .expect("actual native original cell geometry");
        h.click_at(openapp_geo::Point::new(
            (bounds.x0 + 20.0) as f32,
            (bounds.y0 + 9.0) as f32,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((
                handle.block_id_for_test(0),
                openapp_model::CellAddr::new(0, 0)
            ))
        );
        assert!(
            handle
                .caret_rect_signal()
                .peek()
                .is_some_and(|r| r.size.height > 0.0),
            "actual collapsed original cell caret is prepared"
        );
        let format = handle.caret_format();
        assert_eq!(format.bold,FormatState::On,"collapsed native cell toolbar must read its effective boundary style, not an empty range vote");
        assert_eq!(format.color, Some(Color::rgb(111, 22, 155)));
    });
}

#[test]
fn repeated_same_native_body_value_keeps_one_real_undo_step() {
    crate::common::on_main(|| {
        let model = SharedRichDocModel::new(command_document(false));
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        let tree = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.role() == accesskit::Role::TextRun && n.bounds().is_some()),
            "actual original native body glyph geometry exists"
        );
        handle.select(at(0, 0)..at(0, 6));
        let blue = Color::rgb(15, 80, 190);
        handle.set_color(Some(blue));
        assert_eq!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .color,
            Some(blue),
            "first existing public value command really changed its original run"
        );
        let revision = model.revision();
        handle.set_color(Some(blue));
        assert_eq!(
            model.revision(),
            revision,
            "same authored value is a genuine native no-op"
        );
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().paragraph(0).text().style_at(BytePos(0)).color,None,"one native Undo must restore the first real edit; a repeated unchanged value must not add a phantom step");
    });
}
