//! Original physical fields exported after every live model/preparer is gone.
use super::*;
use openapp_text::{DocFieldKind, DocLayoutIndex, DocPageLayout, ResolvedDocAddress};

#[test]
fn f2c_pdf_physical_fields_use_accepted_native_pages_after_owners_drop() {
    openapp_widgets_testkit::on_main(|| {
        let (snapshot, payloads) = {
            let mut model = RichDocModel::new();
            assert!(model.set_page_setup(
                (PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(300.0)
                    .with_page_height(190.0)
                    .with_margin_top(30.0)
                    .with_margin_bottom(25.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0)
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            for page in 1..=10 {
                if page > 1 {
                    model.push_page_break();
                }
                model.push_paragraph(
                    &format!("Original physical body {page}"),
                    RichStyle::plain(),
                );
            }
            let source = model
                .create_region(vec![{
                    let mut sync_fixture = RegionParagraphContent::default();
                    sync_fixture.text = StyledString::with_text("Physical ", {
                        let mut sync_fixture = RichStyle::default();
                        sync_fixture.link = Some("https://example.com/physical-field".into());
                        sync_fixture
                    });
                    sync_fixture
                }])
                .unwrap();
            model
                .set_page_region(
                    PageRegionRole::Header,
                    Some({
                        let mut sync_fixture = PageRegionBinding::new(source);
                        sync_fixture.settings = {
                            let mut sync_fixture = PageRegionSettings::default();
                            sync_fixture.edge_distance = 8.0;
                            sync_fixture.body_gap = 5.0;
                            sync_fixture
                        };
                        sync_fixture
                    }),
                )
                .unwrap();
            let address = model
                .address_of(ResolvedDocAddress::Region {
                    region: source,
                    paragraph: 0,
                    pos: BytePos(9),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let (number, _) = model
                .insert_field_selection(
                    DocSelection::new(address).with_anchor(None),
                    DocFieldKind::PageNumber,
                )
                .unwrap();
            let total = model
                .edit_text(number, openapp_text::DocTextEdit::Insert("/"))
                .unwrap();
            model
                .insert_field_selection(total, DocFieldKind::TotalPages)
                .unwrap();
            let payloads: Vec<_> = model.region(source).unwrap().paragraphs()[0]
                .text()
                .objects()
                .map(|(_, _, payload)| Rc::downgrade(&payload))
                .collect();
            assert_eq!(payloads.len(), 2);
            let registry = EmbedRendererRegistry::new();
            let inputs = style(LayoutDirection::Ltr);
            // Establish that the actual shared producer accepts this source.
            let mut index = DocLayoutIndex::new();
            index.set_block_gap(inputs.block_gap);
            let mut pages = DocPageLayout::new();
            assert!(index
                .prepare_pages(
                    &model,
                    &inputs.text,
                    &mut pages,
                    model.page_setup(),
                    registry.seam(),
                    None
                )
                .unwrap());
            assert_eq!(pages.pages().len(), 10);
            let snapshot = RichDocPdfSnapshot::prepare(&model, inputs, &registry, None)
                .expect("PDF must consume the common accepted field preparation");
            (snapshot, payloads)
        };
        assert_eq!(snapshot.pages().len(), 10);
        assert!(payloads.iter().all(|payload| payload.upgrade().is_some()));
        for page in 0..10 {
            let (_, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
                snapshot.content.clone(),
                page,
                Rect::new(13.0, 17.0, 300.0, 190.0),
                &format!("f2c-fields-native-{page}"),
            );
            assert!(ok);
        }
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default()
                    .with_title("Original physical fields")
                    .with_language("en"),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        output("f2c-fields.pdf", &bytes);
        drop(snapshot);
        assert!(
            payloads.iter().all(|payload| payload.upgrade().is_none()),
            "frozen source/payload ownership retires with its final snapshot"
        );
    });
}

fn counted_variant_source(total: usize) -> (RichDocModel, Vec<std::rc::Weak<dyn Any>>) {
    use openapp_text::{PageRegionOverride, PageRegionVariant};
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(190.0)
            .with_margin_top(25.0)
            .with_margin_bottom(25.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    for page in 1..=total {
        if page > 1 {
            model.push_page_break();
        }
        model.push_paragraph(&format!("Original body {page}"), RichStyle::plain());
    }
    let mut first_payloads = Vec::new();
    for (variant, prefix, tag) in [
        (PageRegionVariant::First, "FIRST\nPhysical ", "first"),
        (PageRegionVariant::Odd, "ODD Physical ", "odd"),
        (PageRegionVariant::Even, "EVEN\nPhysical ", "even"),
    ] {
        let source = model
            .create_region(vec![{
                let mut sync_fixture = RegionParagraphContent::default();
                sync_fixture.text = StyledString::with_text(prefix, {
                    let mut sync_fixture = RichStyle::default();
                    sync_fixture.link = Some(format!("https://example.com/fields/{tag}"));
                    sync_fixture.color = Some(Color::rgb(20, 60, 180));
                    sync_fixture
                });
                sync_fixture
            }])
            .unwrap();
        let address = model
            .address_of(ResolvedDocAddress::Region {
                region: source,
                paragraph: 0,
                pos: BytePos(prefix.len()),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let (number, _) = model
            .insert_field_selection(
                DocSelection::new(address).with_anchor(None),
                DocFieldKind::PageNumber,
            )
            .unwrap();
        let total_at = model
            .edit_text(number, openapp_text::DocTextEdit::Insert("/"))
            .unwrap();
        model
            .insert_field_selection(total_at, DocFieldKind::TotalPages)
            .unwrap();
        if variant == PageRegionVariant::First {
            first_payloads = model.region(source).unwrap().paragraphs()[0]
                .text()
                .objects()
                .map(|(_, _, payload)| Rc::downgrade(&payload))
                .collect();
        }
        model
            .set_page_region_override(
                variant,
                PageRegionRole::Header,
                PageRegionOverride::Bound({
                    let mut sync_fixture = PageRegionBinding::new(source);
                    sync_fixture.settings = {
                        let mut sync_fixture = PageRegionSettings::default();
                        sync_fixture.edge_distance = 6.0;
                        sync_fixture.body_gap = 5.0;
                        sync_fixture
                    };
                    sync_fixture
                }),
            )
            .unwrap();
    }
    (model, first_payloads)
}
fn digit_range_case(total: usize, start: usize, end: usize) {
    openapp_widgets_testkit::on_main(move || {
        let (snapshot, first_payloads) = {
            let (model, weak) = counted_variant_source(total);
            let snapshot = RichDocPdfSnapshot::prepare_range(
                &model,
                style(LayoutDirection::Ltr),
                &EmbedRendererRegistry::new(),
                None,
                start..end,
            )
            .unwrap();
            (snapshot, weak)
        };
        assert_eq!(snapshot.pages().len(), end - start);
        assert_eq!(first_payloads.len(), 2);
        if start > 0 {
            assert!(
                first_payloads
                    .iter()
                    .all(|payload| payload.upgrade().is_none()),
                "an original page range does not retain the unused first-page field source"
            );
        }
        let stem = format!("f2c-fields-{total}-{start}-{end}");
        for page in 0..snapshot.pages().len() {
            let (_, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
                snapshot.content.clone(),
                page,
                Rect::new(13.0, 17.0, 300.0, 190.0),
                &format!("{stem}-native-{page}"),
            );
            assert!(ok);
        }
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default()
                    .with_title("Original field range")
                    .with_language("en"),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        output(&format!("{stem}.pdf"), &bytes);
        output(
            &format!("{stem}.json"),
            serde_json::to_vec_pretty(&serde_json::json!({"total":total,"start":start,
            "end":end,"size_points":[300,190],"native_crop":[13,17,313,207]}))
            .unwrap()
            .as_slice(),
        );
        drop(snapshot);
        assert!(first_payloads
            .iter()
            .all(|payload| payload.upgrade().is_none()));
    });
}
#[test]
fn f2c_pdf_fields_nine_physical_pages() {
    digit_range_case(9, 0, 9);
}
#[test]
fn f2c_pdf_fields_ten_physical_pages() {
    digit_range_case(10, 0, 10);
}
#[test]
fn f2c_pdf_fields_original_ninety_ninth_page_range() {
    digit_range_case(99, 98, 99);
}
#[test]
fn f2c_pdf_fields_original_ninety_ninth_and_hundredth_page_range() {
    digit_range_case(100, 98, 100);
}

#[path = "pdf_complex_fidelity_checks.rs"]
mod complex;
#[path = "pdf_physical_scale_checks.rs"]
mod physical;

#[test]
fn g205_native_character_root_shapes_proofs_and_frozen_pdf_remain_one_context() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            DocAmbientDefaults, KerningPolicy, RunLanguageRole, StyledTextModel as _,
        };
        let registry = EmbedRendererRegistry::new();
        let mut model = RichDocModel::new();
        model.insert_text(openapp_text::DocCaret::start(), "AV mot");
        assert!(model.set_page_setup(
            (openapp_text::PageSetup::default())
                .with_page_width(280.0)
                .with_page_height(180.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
        ));
        let before =
            RichDocPdfSnapshot::prepare(&model, style(LayoutDirection::Ltr), &registry, None)
                .unwrap();
        let rect = Rect::<Committed>::new(0.0, 0.0, 280.0, 180.0);
        let (original, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
            before.content.clone(),
            0,
            rect,
            "g205-default-character-before",
        );
        assert!(ok);
        let mut ambient = DocAmbientDefaults::default();
        ambient.character.kerning = Some(KerningPolicy::Disabled);
        model.set_document_ambient_defaults(Some(ambient)).unwrap();
        let mut root = RichStyle::plain();
        root.font_size = Some(28.0);
        root.languages
            .set(RunLanguageRole::Primary, Some("fr-FR".parse().unwrap()));
        model.set_document_character_defaults(Some(root)).unwrap();
        assert!(model.document_paragraph_defaults().is_none());
        assert_eq!(
            model
                .proofing_text()
                .locale_at(0, &openapp_geo::Locale::EN_US)
                .to_string(),
            "fr-FR"
        );
        assert_eq!(
            model.paragraph(0).text().style_at(openapp_text::BytePos(0)),
            &RichStyle::plain(),
            "context must not materialize direct runs"
        );
        let revision = model.version();
        let current =
            RichDocPdfSnapshot::prepare(&model, style(LayoutDirection::Ltr), &registry, None)
                .unwrap();
        assert_eq!(model.version(), revision);
        let (changed, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
            current.content.clone(),
            0,
            rect,
            "g205-default-character-native-pdf",
        );
        assert!(ok);
        assert_ne!(
            changed, original,
            "native glyph pixels consume the document character root"
        );
        model.set_document_character_defaults(None).unwrap();
        drop(model);
        let (frozen, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
            current.content.clone(),
            0,
            rect,
            "g205-default-character-frozen-after-owner-drop",
        );
        assert!(ok);
        assert_eq!(changed, frozen);
        let (restored, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
            before.content.clone(),
            0,
            rect,
            "g205-default-character-original-snapshot",
        );
        assert!(ok);
        assert_eq!(original, restored);
        let bytes = current
            .to_bytes(
                &PdfMetadata::default().with_title("Native immutable character defaults"),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
    });
}
