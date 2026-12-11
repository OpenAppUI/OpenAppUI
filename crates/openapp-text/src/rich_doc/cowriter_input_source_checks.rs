use super::*;
fn at(model: &RichDocModel, index: usize) -> DocAddress {
    DocAddress::Document {
        block: model.block(index).id(),
        pos: BytePos(0),
        affinity: crate::Affinity::Downstream,
    }
}
#[test]
fn g238_region_leading_context_and_copy_preserve_pending_boundary_contract() {
    let mut model = RichDocModel::new();
    let style = RichStyle {
        bold: true,
        font_size: Some(14.0),
        ..Default::default()
    };
    let mut text = StyledString::with_text("first", RichStyle::plain());
    text.set_style(BytePos(0)..BytePos(5), style.clone());
    let region = model
        .create_region(vec![RegionParagraphContent {
            text,
            ..Default::default()
        }])
        .unwrap();
    let block = model.region(region).unwrap().paragraphs()[0].id();
    let address = DocAddress::Region {
        region,
        block,
        pos: BytePos(0),
        affinity: crate::Affinity::Downstream,
    };
    let selection = DocSelection {
        caret: address,
        anchor: None,
    };
    assert!(
        model
            .run_format(selection)
            .unwrap()
            .insertion_style()
            .unwrap()
            .bold
    );
    let after = model
        .edit_text(selection, crate::DocTextEdit::Insert("X"))
        .unwrap();
    let source = model.region(region).unwrap().paragraphs()[0].text();
    assert_eq!(source.style_at(BytePos(0)), &style);
    assert_eq!(source.style_at(BytePos(1)), &style);
    assert_ne!(after.caret, address);
    let body = at(&model, 0);
    model
        .edit_text(
            DocSelection {
                caret: body,
                anchor: None,
            },
            crate::DocTextEdit::Insert("B"),
        )
        .unwrap();
    assert!(!model.paragraph(0).text().style_at(BytePos(0)).bold);
}
#[test]
fn g241_dormant_sources_survive_activation_and_previous_links() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "one");
    model.push_paragraph("two", RichStyle::plain());
    let ordinary = model
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("ordinary", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let first = model
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("first", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let bound = |region| PageRegionBinding {
        region,
        settings: Default::default(),
    };
    model
        .set_page_region(PageRegionRole::Header, Some(bound(ordinary)))
        .unwrap();
    model
        .set_page_region_override(
            PageRegionVariant::First,
            PageRegionRole::Header,
            PageRegionOverride::Bound(bound(first)),
        )
        .unwrap();
    assert_eq!(
        model
            .page_region_for_page(PageRegionRole::Header, 0)
            .unwrap()
            .region,
        first
    );
    assert!(model.set_page_region_activation(PageRegionActivation {
        first: Some(false),
        even: None
    }));
    assert_eq!(
        model
            .page_region_for_page(PageRegionRole::Header, 0)
            .unwrap()
            .region,
        ordinary
    );
    assert!(model.page_region_sources().contains(&first));
    let mut a = DocSectionProperties {
        region_activation: PageRegionActivation {
            first: Some(false),
            even: Some(false),
        },
        ..Default::default()
    };
    a.regions[0] = DocSectionRegionChoice::Bound(bound(ordinary));
    a.region_variants[0][0] = DocSectionRegionChoice::Bound(bound(first));
    model.create_section(at(&model, 0), a).unwrap();
    let mut b = DocSectionProperties {
        region_activation: PageRegionActivation {
            first: Some(true),
            even: Some(true),
        },
        ..Default::default()
    };
    b.region_variants[0][0] = DocSectionRegionChoice::Previous { settings: None };
    let section = model.create_section(at(&model, 1), b).unwrap();
    let resolved = model.resolved_section_sources();
    assert_eq!(
        resolved[1].overrides[0][0],
        PageRegionOverride::Bound(bound(first))
    );
    let graph = model.target_graph();
    let mapping = model.restore_target_graph(&graph).unwrap();
    assert_eq!(
        model.sections()[1].properties.region_activation.first,
        Some(true)
    );
    assert!(mapping.sections.contains_key(&section.get()));
    assert!(!model.set_page_region_activation(model.page_region_activation()));
    assert!(model.set_page_region_activation(PageRegionActivation {
        first: Some(true),
        even: None
    }));
    assert_eq!(
        model
            .page_region_for_page(PageRegionRole::Header, 0)
            .unwrap()
            .region,
        first
    );
}

#[test]
fn g240_first_paper_policy_is_orthogonal_to_padding_ink_and_preserves_native_default() {
    openapp_test_worker::on_main(|| {
        for first_paper in [false, true] {
            for suppress in [false, true] {
                let mut m = RichDocModel::new();
                m.insert_text(DocCaret::start(), "before");
                let content = m.push_paragraph("after", RichStyle::plain());
                let setup = (crate::PageSetup::default())
                    .with_page_width(300.0)
                    .with_page_height(200.0)
                    .with_margin_top(25.0)
                    .with_margin_bottom(25.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0);
                assert!(m.set_page_setup(setup.clone()));
                let first = m
                    .create_region(vec![RegionParagraphContent {
                        text: StyledString::with_text("first", RichStyle::plain()),
                        ..Default::default()
                    }])
                    .unwrap();
                let parity = m
                    .create_region(vec![RegionParagraphContent {
                        text: StyledString::with_text("parity", RichStyle::plain()),
                        ..Default::default()
                    }])
                    .unwrap();
                let binding = |region| PageRegionBinding {
                    region,
                    settings: PageRegionSettings {
                        edge_distance: 3.0,
                        body_gap: 2.0,
                        ..Default::default()
                    },
                };
                let mut properties = DocSectionProperties {
                    page_setup: setup.clone(),
                    break_kind: DocSectionBreak::OddPage,
                    first_region_page: if first_paper {
                        DocSectionFirstRegionPage::FirstPaper
                    } else {
                        Default::default()
                    },
                    blank_regions: if suppress {
                        DocSectionBlankRegions::SuppressAutomaticPadding
                    } else {
                        Default::default()
                    },
                    ..Default::default()
                };
                properties.region_variants[0][0] = DocSectionRegionChoice::Bound(binding(first));
                properties.regions[0] = DocSectionRegionChoice::Bound(binding(parity));
                m.create_section(at(&m, 1), properties).unwrap();
                let mut index = crate::DocLayoutIndex::new();
                let mut pages = crate::DocPageLayout::new();
                index
                    .prepare_pages(
                        &m,
                        &crate::TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
                        &mut pages,
                        setup,
                        None,
                        None,
                    )
                    .unwrap();
                assert_eq!(pages.pages().len(), 3);
                assert_eq!(pages.page_for_block(content), Some(2));
                assert!(pages.pages()[1].is_automatic_padding());
                assert_eq!(
                    pages.pages()[1]
                        .region_layout(PageRegionRole::Header)
                        .is_none(),
                    suppress
                );
                assert_eq!(
                    pages.pages()[2]
                        .region_layout(PageRegionRole::Header)
                        .unwrap()
                        .0,
                    if first_paper { parity } else { first }
                );
            }
        }
    });
}
