//! Explicit physical units preserve the already accepted native page plan.
use super::*;
fn letter() -> RichDocPdfSnapshot {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(816.0)
            .with_page_height(1056.0)
            .with_margin_top(96.0)
            .with_margin_bottom(96.0)
            .with_margin_left(96.0)
            .with_margin_right(96.0)
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    model.push_paragraph("Twelve point text on Letter paper", RichStyle::plain());
    let mut input = style(LayoutDirection::Ltr);
    input.text.font_size = 16.0;
    RichDocPdfSnapshot::prepare(&model, input, &EmbedRendererRegistry::new(), None).unwrap()
}
#[test]
fn g139_letter_and_twelve_point_text_convert_without_native_repreparation() {
    openapp_widgets_testkit::on_main(|| {
        let original = letter();
        let native_pages = format!("{:?}", original.pages());
        assert_eq!(
            original.page_size(),
            Size {
                width: 816.0,
                height: 1056.0
            }
        );
        let physical = original.clone().with_points_per_unit(72.0 / 96.0).unwrap();
        assert_eq!(
            physical.page_size(),
            Size {
                width: 612.0,
                height: 792.0
            }
        );
        assert_eq!(
            format!("{:?}", physical.pages()),
            native_pages,
            "unit conversion preserves every accepted native fragment"
        );
        assert_eq!(original.points_per_unit(), 1.0);
        assert_eq!(physical.points_per_unit(), 0.75);
        for (label, snapshot) in [("native", original), ("points", physical)] {
            for dpi in [72.0, 288.0] {
                output(
                    &format!("g139-letter-{label}-dpi{}.pdf", dpi as u32),
                    &snapshot
                        .to_bytes(
                            &PdfMetadata::default().with_title("Native Letter unit mapping"),
                            PdfOptions::default().with_raster_dpi(dpi),
                            PdfFontPolicy::RejectUnresolved,
                        )
                        .unwrap(),
                );
            }
        }
    });
}
#[test]
fn g139_invalid_or_overflowing_physical_units_refuse_without_changing_snapshot() {
    openapp_widgets_testkit::on_main(|| {
        let source = letter();
        let pages = format!("{:?}", source.pages());
        for bad in [
            0.0,
            -0.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
        ] {
            assert!(matches!(
                source.clone().with_points_per_unit(bad),
                Err(RichDocPdfError::InvalidPhysicalScale)
            ));
            assert_eq!(source.points_per_unit(), 1.0);
            assert_eq!(format!("{:?}", source.pages()), pages);
        }
        let scale = source
            .clone()
            .with_points_per_unit(0.5)
            .unwrap()
            .with_points_per_unit(0.75)
            .unwrap();
        assert_eq!(
            scale.page_size(),
            Size {
                width: 612.0,
                height: 792.0
            },
            "explicit authoring unit mapping is absolute, not accumulated zoom"
        );
    });
}
#[test]
fn g139_native_callbacks_keep_print_context_and_do_not_measure_again() {
    openapp_widgets_testkit::on_main(|| {
        let measures = Rc::new(Cell::new(0));
        let paints = Rc::new(Cell::new(0));
        let renderer = Rc::new(Object {
            measures: measures.clone(),
            paints: paints.clone(),
        });
        let mut model = RichDocModel::new();
        model.push_paragraph("native vector object", RichStyle::plain());
        let address = model
            .address_of(openapp_text::ResolvedDocAddress::Document {
                caret: DocCaret::start(),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        model
            .insert_object_selection(
                DocSelection::new(address).with_anchor(None),
                Rc::new(731usize),
            )
            .unwrap();
        let snapshot = RichDocPdfSnapshot::prepare(
            &model,
            style(LayoutDirection::Ltr),
            &EmbedRendererRegistry::new(),
            Some(renderer),
        )
        .unwrap();
        let prepared_measures = measures.get();
        assert!(prepared_measures > 0);
        drop(model);
        for (scale, label) in [(1.0, "native"), (0.75, "points")] {
            let physical = snapshot.clone().with_points_per_unit(scale).unwrap();
            output(
                &format!("g139-object-{label}.pdf"),
                &physical
                    .to_bytes(
                        &Default::default(),
                        Default::default(),
                        PdfFontPolicy::RejectUnresolved,
                    )
                    .unwrap(),
            );
            assert_eq!(
                measures.get(),
                prepared_measures,
                "physical export must not shape or measure authored content again"
            );
        }
        assert_eq!(paints.get(), 2);
    });
}

#[test]
fn g157_uppercase_roman_markers_export_in_body_cell_and_independent_region() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::*;
        let mut model = RichDocModel::new();
        let sequence = model.create_list_instance();
        let props = (openapp_text::ParagraphProps::default())
            .with_list(ListStyle::Numbered)
            .with_number_style(NumberStyle::UpperRoman)
            .with_list_instance(Some(sequence));
        for text in ["BODY ONE", "BODY TWO"] {
            model
                .push_stored_paragraph(
                    StyledString::with_text(text, RichStyle::plain()),
                    props,
                    Default::default(),
                )
                .unwrap();
        }
        model.push_table(1, 1);
        let mut cell = StyledParagraphCell::with_text("CELL THREE", RichStyle::plain());
        cell.paras[0].props = props;
        assert!(model.set_table_cell(2, openapp_model::CellAddr::new(0, 0), cell));
        let region = model
            .create_region(vec![{
                let mut sync_fixture = RegionParagraphContent::default();
                sync_fixture.text = StyledString::with_text("HEADER ONE", RichStyle::plain());
                sync_fixture.props = props;
                sync_fixture
            }])
            .unwrap();
        model
            .set_page_region(
                PageRegionRole::Header,
                Some({
                    let mut sync_fixture = PageRegionBinding::new(region);
                    sync_fixture.settings = {
                        let mut sync_fixture = PageRegionSettings::default();
                        sync_fixture.edge_distance = 0.0;
                        sync_fixture.body_gap = 0.0;
                        sync_fixture
                    };
                    sync_fixture
                }),
            )
            .unwrap();
        let snapshot = RichDocPdfSnapshot::prepare(
            &model,
            style(LayoutDirection::Ltr),
            &EmbedRendererRegistry::new(),
            None,
        )
        .unwrap()
        .with_points_per_unit(0.75)
        .unwrap();
        drop(model);
        output(
            "g157-uppercase-roman-native-stories.pdf",
            &snapshot
                .to_bytes(
                    &Default::default(),
                    Default::default(),
                    PdfFontPolicy::RejectUnresolved,
                )
                .unwrap(),
        );
    });
}
