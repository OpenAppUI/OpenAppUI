//! Actual stored bindings precede the common native consumer implementation.
use openapp_geo::LayoutDirection;
use openapp_geo::{
    space::{Local, Rect},
    Size,
};
use openapp_paint::Color;
use openapp_text::{
    Affinity, BytePos, CellCaret, DocAddress, DocCaret, DocCharacterStyle, DocLayoutIndex,
    DocObjectRenderer, DocPageLayout, DocParagraphStyle, DocSelection, DocTextEdit, HeadingLevel,
    ObjectMeasureCtx, PageRegionBinding, PageRegionRole, PageRegionSettings, ParagraphFormatting,
    ParagraphProps, RegionParagraphContent, ResolvedDocAddress, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell, StyledString, TextLayoutEngine, TextStyle,
};
use std::{any::Any, cell::RefCell, rc::Rc};
fn at(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}
fn body(d: &RichDocModel, block: usize, pos: usize) -> DocAddress {
    d.address_of(ResolvedDocAddress::Document {
        caret: at(block, pos),
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn cell(d: &RichDocModel, pos: usize) -> DocAddress {
    d.address_of(ResolvedDocAddress::Cell {
        caret: CellCaret::new(0, 0, 0, BytePos(pos)),
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn point(caret: DocAddress) -> DocSelection {
    DocSelection::new(caret)
}
fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}
fn definition(size: Option<f32>) -> DocParagraphStyle {
    DocParagraphStyle::new("Named paragraph".into())
        .with_paragraph(ParagraphProps::default().with_font_size(size))
        .with_character(RichStyle::plain())
        .with_tab_stops(Default::default())
}
fn height(text: &str, size: f32) -> f32 {
    TextLayoutEngine::new()
        .layout(
            text,
            &TextStyle::plain(size, Color::rgb(0, 0, 0)),
            500.0,
            LayoutDirection::Ltr,
        )
        .height()
}
fn shape(index: &DocLayoutIndex, in_cell: bool) -> &Rc<openapp_text::LaidOutParagraph> {
    if in_cell {
        let openapp_text::BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("actual original table")
        };
        &rows[0].cells[0].paras[0].shaped
    } else {
        index.entries()[0].shaped().unwrap()
    }
}
fn named_glyph(in_cell: bool) {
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
    let id = d.create_paragraph_style(definition(Some(48.0))).unwrap();
    let address = if in_cell { cell(&d, 0) } else { body(&d, 0, 0) };
    assert!(d.bind_paragraph_style(point(address), Some(&id)).unwrap());
    let mut index = DocLayoutIndex::new();
    index.relayout(&d, &base(), 500.0);
    let expected = height("native", 48.0);
    assert!(expected > 40.0, "actual native large glyph control");
    assert_eq!(
        shape(&index, in_cell).height(),
        expected,
        "stored named paragraph size must reach the actual native glyph shaper"
    );
}
#[test]
fn named_body_paragraph_defaults_reach_actual_native_glyph_height() {
    named_glyph(false);
}
#[test]
fn named_cell_paragraph_defaults_reach_actual_native_glyph_height() {
    named_glyph(true);
}
#[test]
fn named_shared_region_defaults_reach_native_shapes_and_actual_body_reserve() {
    let mut d = RichDocModel::new();
    d.push_paragraph("body", RichStyle::plain());
    let id = d.create_paragraph_style(definition(Some(112.0))).unwrap();
    let region = d
        .create_region(vec![RegionParagraphContent::default()
            .with_formatting(
                ParagraphFormatting::default()
                    .with_named_style(Some(d.paragraph_style_binding(&id).unwrap())),
            )
            .with_text(StyledString::with_text("region", RichStyle::plain()))])
        .unwrap();
    d.set_page_region(
        PageRegionRole::Header,
        Some(
            PageRegionBinding::new(region).with_settings(
                PageRegionSettings::default()
                    .with_edge_distance(0.0)
                    .with_body_gap(0.0),
            ),
        ),
    )
    .unwrap();
    let mut index = DocLayoutIndex::new();
    index.relayout(&d, &base(), 500.0);
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, d.page_setup()).unwrap();
    let (source, rect, entries) = pages.pages()[0]
        .region_layout(PageRegionRole::Header)
        .unwrap();
    assert_eq!(source, region);
    let expected = height("region", 112.0);
    assert!(expected > d.page_setup().margin_top);
    assert_eq!(
        entries[0].shaped().unwrap().height(),
        expected,
        "shared source must use named native paragraph defaults"
    );
    assert_eq!(rect.size.height, expected);
    assert_eq!(pages.pages()[0].body_rect().origin.y, expected);
}
struct Provider(RefCell<Vec<TextStyle>>);
impl DocObjectRenderer for Provider {
    fn measure(&self, _: &dyn Any, ctx: &ObjectMeasureCtx) -> Size {
        self.0.borrow_mut().push(ctx.style.clone());
        Size {
            width: ctx.style.font_size,
            height: ctx.style.font_size,
        }
    }
    fn paint(&self, _: &dyn Any, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
}
#[test]
fn named_paragraph_character_defaults_reach_the_original_inline_object_measure() {
    let mut d = RichDocModel::new();
    d.push_paragraph("x", RichStyle::plain());
    d.insert_object(at(0, 0), Rc::new(7u32));
    let mut value = definition(None);
    value.character = RichStyle::plain()
        .with_font_size(Some(40.0))
        .with_bold(true)
        .with_color(Some(Color::rgb(111, 22, 155)));
    let id = d.create_paragraph_style(value).unwrap();
    d.bind_paragraph_style(point(body(&d, 0, 0)), Some(&id))
        .unwrap();
    let provider = Provider(RefCell::new(Vec::new()));
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&d, &base(), 500.0, None, Some(&provider));
    assert_eq!(provider.0.borrow().len(), 1);
    assert_eq!(
        provider.0.borrow()[0].font_size,
        40.0,
        "original object uses the same named paragraph run defaults as glyphs"
    );
    assert_eq!(provider.0.borrow()[0].color, Color::rgb(111, 22, 155));
    assert_eq!(
        provider.0.borrow()[0].weight,
        openapp_text::FontWeight::Bold
    );
    assert_eq!(
        index.entries()[0].shaped().unwrap().placeholder_rects()[0]
            .size
            .width,
        40.0
    );
}
#[test]
fn named_semantic_heading_defaults_reach_the_native_outline_without_style_name_inference() {
    let mut d = RichDocModel::new();
    d.push_paragraph("title", RichStyle::plain());
    let mut value = definition(None);
    value.paragraph.heading = Some(HeadingLevel::H2);
    let id = d.create_paragraph_style(value).unwrap();
    let address = body(&d, 0, 0);
    d.bind_paragraph_style(point(address), Some(&id)).unwrap();
    assert_eq!(
        d.paragraph(0).effective_props().heading,
        Some(HeadingLevel::H2)
    );
    let outline = d.outline();
    assert_eq!(
        outline.entries.len(),
        1,
        "native outline must read effective typed heading defaults"
    );
    assert_eq!(outline.entries[0].address, address);
    assert_eq!(outline.entries[0].level, HeadingLevel::H2);
}
#[test]
fn named_semantic_heading_defaults_reach_actual_accesskit_heading_nodes() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        d.push_paragraph("title", RichStyle::plain());
        let mut value = definition(None);
        value.paragraph.heading = Some(HeadingLevel::H2);
        let id = d.create_paragraph_style(value).unwrap();
        d.bind_paragraph_style(point(body(&d, 0, 0)), Some(&id))
            .unwrap();
        let area = openapp_widgets::rich_doc_area_shared(SharedRichDocModel::new(d));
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
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.role() == accesskit::Role::TextRun && n.bounds().is_some()),
            "actual native character geometry exists"
        );
        openapp_widgets_testkit::dump(&mut h, "f5b-common-heading-original").unwrap();
        let nodes: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::Heading)
            .collect();
        assert_eq!(
            nodes.len(),
            1,
            "actual AX must consume inherited typed semantic heading"
        );
        assert_eq!(nodes[0].1.level(), Some(2));
    });
}
#[test]
fn named_paragraph_defaults_reach_existing_native_toolbar_readback() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        d.push_paragraph("title", RichStyle::plain());
        let mut value = definition(Some(32.0));
        value.paragraph.align = openapp_text::TextAlign::Center;
        let id = d.create_paragraph_style(value).unwrap();
        d.bind_paragraph_style(point(body(&d, 0, 0)), Some(&id))
            .unwrap();
        let area = openapp_widgets::rich_doc_area_shared(SharedRichDocModel::new(d));
        let handle = area.handle();
        let _h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        let format = handle.caret_format();
        assert_eq!(
            format.paragraph_font_size,
            Some(32.0),
            "toolbar must read named native paragraph defaults"
        );
        assert_eq!(format.align, Some(openapp_text::TextAlign::Center));
    });
}
fn empty_named_preview(in_cell: bool) {
    let mut d = RichDocModel::new();
    let id = d
        .create_character_style(
            DocCharacterStyle::new("Character".into())
                .with_character(RichStyle::plain().with_font_size(Some(48.0))),
        )
        .unwrap();
    let style = RichStyle::plain().with_named_style(Some(d.character_style_binding(&id).unwrap()));
    if in_cell {
        d.push_table(1, 1);
        assert!(d.set_table_cell(
            0,
            openapp_model::CellAddr::new(0, 0),
            StyledParagraphCell::with_text("a", style)
        ));
        d.edit_text(point(cell(&d, 1)), DocTextEdit::Split).unwrap();
        d.push_paragraph("parked", RichStyle::plain());
    } else {
        d.push_paragraph("a", style);
        d.edit_text(point(body(&d, 0, 1)), DocTextEdit::Split)
            .unwrap();
    }
    let model = SharedRichDocModel::new(d);
    let area = openapp_widgets::rich_doc_area_shared(model.clone());
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 640.0,
        height: 400.0,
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
        let (_, n) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Cell)
            .unwrap();
        let b = n.bounds().unwrap();
        h.click_at(openapp_geo::Point::new(
            (b.x0 + 20.0) as f32,
            (b.y0 + 12.0) as f32,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((
                handle.block_id_for_test(0),
                openapp_model::CellAddr::new(0, 0)
            ))
        );
        handle.select_all();
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::ArrowRight,
                modifiers: Default::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
    } else {
        handle.select(at(1, 0)..at(1, 0));
    }
    openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
    let before = handle.caret_rect_signal().peek().unwrap();
    assert!(
        before.size.height > 40.0,
        "actual committed empty named tail uses native48px font"
    );
    let revision = model.revision();
    h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
        preedit: "n".into(),
        cursor: Some((1, 1)),
    });
    h.tick_until_idle();
    assert_eq!(
        model.revision(),
        revision,
        "preedit is not committed model text"
    );
    let after = handle.caret_rect_signal().peek().unwrap();
    openapp_widgets_testkit::dump(
        &mut h,
        if in_cell {
            "f5b-common-cell-preedit-original"
        } else {
            "f5b-common-body-preedit-original"
        },
    )
    .unwrap();
    assert_eq!(
        after.size.height, before.size.height,
        "actual native preedit must inherit the same empty boundary style as committed typing"
    );
    // Count non-caret ink rows, so a committed-height caret cannot mask a tiny
    // preview glyph. Sample the actual local background rather than assuming a theme.
    let frame = h.snapshot();
    let pixels = frame.rgba();
    let width = frame.width() as usize;
    let left = before.origin.x.max(0.0) as usize;
    let top = before.origin.y.max(0.0) as usize;
    let right = (left + 180).min(width);
    let bottom = (top + before.size.height.ceil() as usize).min(frame.height() as usize);
    assert!(right > left + 100 && bottom > top + 40);
    let bg_at = ((top + (bottom - top) / 2) * width + right - 1) * 4;
    let background = &pixels[bg_at..bg_at + 4];
    let ink_rows = (top..bottom)
        .filter(|y| {
            (left..right)
                .filter(|x| {
                    if (*x as f32 - after.origin.x).abs() < 3.0 {
                        return false;
                    }
                    let at = (*y * width + *x) * 4;
                    (0..3)
                        .map(|c| pixels[at + c].abs_diff(background[c]) as u32)
                        .sum::<u32>()
                        > 100
                })
                .count()
                >= 3
        })
        .count();
    assert!(
        ink_rows >= 20,
        "actual native48px preedit glyph must have substantial non-caret ink, got{ink_rows}rows"
    );
}
#[test]
fn native_empty_body_preedit_inherits_its_carried_named_boundary_style() {
    crate::common::on_main(|| empty_named_preview(false));
}
#[test]
fn native_empty_cell_preedit_inherits_its_carried_named_boundary_style() {
    crate::common::on_main(|| empty_named_preview(true));
}
#[test]
fn native_unbound_body_and_cell_default_control_keeps_actual_glyph_metrics() {
    for in_cell in [false, true] {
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
        let mut index = DocLayoutIndex::new();
        index.relayout(&d, &base(), 500.0);
        assert_eq!(shape(&index, in_cell).height(), height("native", 14.0));
        assert!(shape(&index, in_cell).height() > 0.0);
    }
}

mod f5b_common_controls;

mod f5b_native_command_originals;

mod f5b_native_command_controls;
