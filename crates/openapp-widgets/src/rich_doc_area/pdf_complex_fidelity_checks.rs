//! Original editor/export matrix across merged native table continuations.
use super::*;
// One actual editor and the public frozen export consume the same original
// source and opaque provider. The PDF is independently parsed/rendered outside
// this test; retained physical page fragments are compared before owner drop.
fn complex_source(rtl: bool) -> RichDocModel {
    use openapp_text::{
        AnchorGravity, DocCellBorder, DocCellBorders, DocCellProps, DocCellVerticalAlign,
        ListStyle, PageRegionOverride, PageRegionVariant,
    };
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
            .with_column_count(2)
            .with_column_gap(12.0)
    ));
    let intro = if rtl {
        "שלום native\t12.45"
    } else {
        "Native intro\t12.45"
    };
    let id = model.push_paragraph(intro, {
        let mut sync_fixture = RichStyle::default();
        sync_fixture.link = Some("https://example.com/complex/body".into());
        sync_fixture
    });
    model.set_paragraph_props(
        0,
        (openapp_text::ParagraphProps::default())
            .with_indents({
                let mut sync_fixture = ParagraphIndents::default();
                sync_fixture.first_line = -8.0;
                sync_fixture
            })
            .with_pagination({
                let mut sync_fixture = ParagraphPagination::default();
                sync_fixture.keep_with_next = true;
                sync_fixture
            }),
    );
    model
        .set_paragraph_tabs(
            DocSelection::new(DocAddress::Document {
                block: id,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            })
            .with_anchor(None),
            Some(ParagraphTabs::new(
                [{
                    let mut sync_fixture = TabStop::new(76.0);
                    sync_fixture.alignment = TabAlignment::Decimal('.');
                    sync_fixture.leader = TabLeader::Dots;
                    sync_fixture
                }],
                None,
            )),
        )
        .unwrap();
    let body = model.block_count();
    model.push_paragraph(
        "Résumé cafe\u{301} office ffi مرحبا بالعالم",
        RichStyle::plain(),
    );
    model.set_paragraph_props(
        body,
        (openapp_text::ParagraphProps::default())
            .with_list(ListStyle::Bullet)
            .with_indents({
                let mut sync_fixture = ParagraphIndents::default();
                sync_fixture.first_line = 9.0;
                sync_fixture
            })
            .with_pagination({
                let mut sync_fixture = ParagraphPagination::default();
                sync_fixture.keep_together = true;
                sync_fixture.orphan_lines = 2;
                sync_fixture.widow_lines = 2;
                sync_fixture
            }),
    );
    model.push_column_break();
    let table = model.block_count();
    model.push_table(4, 3);
    assert!(model.set_table_header_rows(table, 1));
    for row in 0..4 {
        for col in 0..3 {
            let mut text = StyledString::with_text(
                if row == 0 {
                    format!("HEAD{col}")
                } else if (row, col) == (1, 0) {
                    "MERGED original\t7.25 ".into()
                } else if (row, col) == (1, 2) {
                    "SPLIT neighbor\n".repeat(10)
                } else {
                    format!("R{row}C{col}")
                },
                {
                    let mut sync_fixture = RichStyle::default();
                    sync_fixture.link =
                        Some(format!("https://example.com/complex/cell/{row}/{col}"));
                    sync_fixture
                },
            );
            if (row, col) == (1, 0) {
                text.insert_object(BytePos(text.as_str().len()), Rc::new(AssetKind::Image));
                text.insert_object(BytePos(text.as_str().len()), Rc::new(AssetKind::Fraction));
            }
            assert!(model.set_table_cell(table, CellAddr::new(row, col), {
                let mut sync_fixture = StyledParagraphCell::default();
                sync_fixture.paras = vec![{
                    let mut sync_fixture = CellParagraph::default();
                    sync_fixture.text = text;
                    sync_fixture.props = (openapp_text::ParagraphProps::default())
                        .with_indents({
                            let mut sync_fixture = ParagraphIndents::default();
                            sync_fixture.first_line = if row == 1 { -5.0 } else { 3.0 };
                            sync_fixture
                        })
                        .with_pagination({
                            let mut sync_fixture = ParagraphPagination::default();
                            sync_fixture.orphan_lines = 2;
                            sync_fixture.widow_lines = 2;
                            sync_fixture
                        });
                    sync_fixture.formatting = {
                        let mut sync_fixture = openapp_text::ParagraphFormatting::default();
                        sync_fixture.tab_stops = Some(ParagraphTabs::new(
                            [{
                                let mut sync_fixture = TabStop::new(55.0);
                                sync_fixture.alignment = TabAlignment::Trailing;
                                sync_fixture.leader = TabLeader::Dashes;
                                sync_fixture
                            }],
                            None,
                        ));
                        sync_fixture
                    };
                    sync_fixture
                }];
                sync_fixture
            }));
        }
    }
    let border = DocCellBorder::Solid {
        color: Color::rgb(60, 90, 130),
        width: 1.5,
    };
    assert!(model.set_table_cell_props(table, CellAddr::new(1, 0), {
        let mut sync_fixture = DocCellProps::default();
        sync_fixture.insets = Default::default();
        sync_fixture.direct = Default::default();
        sync_fixture.fill = Some(Color::rgb(235, 245, 250));
        sync_fixture.vertical_align = DocCellVerticalAlign::Center;
        sync_fixture.borders = {
            let mut sync_fixture = DocCellBorders::default();
            sync_fixture.top = border;
            sync_fixture.right = border;
            sync_fixture.bottom = border;
            sync_fixture.left = border;
            sync_fixture
        };
        sync_fixture
    }));
    assert!(model.set_table_cell_props(table, CellAddr::new(3, 2), {
        let mut sync_fixture = DocCellProps::default();
        sync_fixture.insets = Default::default();
        sync_fixture.fill = Some(Color::rgb(250, 240, 230));
        sync_fixture.vertical_align = DocCellVerticalAlign::Bottom;
        sync_fixture
    }));
    assert!(model.resize_row(table, 3, 55.0));
    assert!(model.merge_table_cells(table, openapp_model::CellRect::new(1, 0, 2, 1)));
    model.push_page_break();
    let target = model.push_paragraph("FINAL reference target", RichStyle::plain());
    let anchor = model
        .create_anchor(
            DocAddress::Document {
                block: target,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            },
            AnchorGravity::Before,
        )
        .unwrap();
    for (variant, prefix) in [
        (PageRegionVariant::First, "FIRST"),
        (PageRegionVariant::Odd, "ODD"),
        (PageRegionVariant::Even, "EVEN\n"),
    ] {
        let source = model
            .create_region(vec![{
                let mut sync_fixture = RegionParagraphContent::default();
                sync_fixture.text = StyledString::with_text(format!("{prefix} physical "), {
                    let mut sync_fixture = RichStyle::default();
                    sync_fixture.link = Some("https://example.com/complex/header".into());
                    sync_fixture
                });
                sync_fixture
            }])
            .unwrap();
        let len = model.region(source).unwrap().paragraphs()[0]
            .text()
            .as_str()
            .len();
        let at = model
            .address_of(ResolvedDocAddress::Region {
                region: source,
                paragraph: 0,
                pos: BytePos(len),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let (number, _) = model
            .insert_field_selection(
                DocSelection::new(at).with_anchor(None),
                DocFieldKind::PageNumber,
            )
            .unwrap();
        let total = model
            .edit_text(number, openapp_text::DocTextEdit::Insert("/"))
            .unwrap();
        model
            .insert_field_selection(total, DocFieldKind::TotalPages)
            .unwrap();
        model
            .set_page_region_override(
                variant,
                PageRegionRole::Header,
                PageRegionOverride::Bound({
                    let mut sync_fixture = PageRegionBinding::new(source);
                    sync_fixture.settings = {
                        let mut sync_fixture = PageRegionSettings::default();
                        sync_fixture.edge_distance = 5.0;
                        sync_fixture.body_gap = 4.0;
                        sync_fixture
                    };
                    sync_fixture
                }),
            )
            .unwrap();
    }
    let footer = model
        .create_region(vec![{
            let mut sync_fixture = RegionParagraphContent::default();
            sync_fixture.text = StyledString::with_text("Target ", {
                let mut sync_fixture = RichStyle::default();
                sync_fixture.link = Some("https://example.com/complex/footer".into());
                sync_fixture
            });
            sync_fixture
        }])
        .unwrap();
    let at = model
        .address_of(ResolvedDocAddress::Region {
            region: footer,
            paragraph: 0,
            pos: BytePos(7),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    model
        .insert_field_selection(
            DocSelection::new(at).with_anchor(None),
            DocFieldKind::PageReference(anchor),
        )
        .unwrap();
    model
        .set_page_region(
            PageRegionRole::Footer,
            Some({
                let mut sync_fixture = PageRegionBinding::new(footer);
                sync_fixture.settings = {
                    let mut sync_fixture = PageRegionSettings::default();
                    sync_fixture.edge_distance = 5.0;
                    sync_fixture.body_gap = 4.0;
                    sync_fixture
                };
                sync_fixture
            }),
        )
        .unwrap();
    model
}
fn complex_editor_parity(rtl: bool) {
    openapp_widgets_testkit::on_main(move || {
        use openapp_geo::LayoutDirection;
        use openapp_platform::WindowId;
        use openapp_widget::{Styled as _, WidgetApp};
        let _theme = openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
        openapp_text::install_default_text_model_registry_factory();
        let measured = Rc::new(Cell::new(0));
        let engine = openapp_text::TextLayoutEngine::new();
        let base = TextStyle::plain(11.0, Color::rgb(25, 30, 40));
        let assets = Assets {
            image: openapp_paint::Image::from_encoded_bytes(
                &openapp_paint::test_support::fixtures::quad_png_bytes([
                    [20, 180, 80, 255],
                    [240, 160, 15, 255],
                    [45, 80, 210, 255],
                    [210, 35, 90, 255],
                ]),
            )
            .unwrap(),
            numerator: engine
                .layout("x² + y²", &base, f32::INFINITY, LayoutDirection::Ltr)
                .recorded(),
            denominator: engine
                .layout("z²", &base, f32::INFINITY, LayoutDirection::Ltr)
                .recorded(),
            measures: measured.clone(),
        };
        let model = openapp_text::SharedRichDocModel::new(complex_source(rtl));
        let area = crate::rich_doc_area_shared(model.clone())
            .font_size(12.0)
            .paged(true)
            .page_zoom(1.0)
            .object_renderer(assets);
        let handle = area.handle();
        handle.set_spellcheck(false);
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 340.0,
            height: 250.0,
        })
        .unpainted()
        .install(
            WidgetApp::new_once(move || WidgetApp::root(area))
                .theme(openapp_signals::Signal::new(Theme::light())),
        );
        h.app_mut().set_layout_direction(
            WindowId::MAIN,
            if rtl {
                LayoutDirection::Rtl
            } else {
                LayoutDirection::Ltr
            },
        );
        h.tick_until_idle();
        assert_eq!(
            h.focused_widget(),
            None,
            "no editor caret or selected-cell chrome in parity capture"
        );
        let (inputs, objects) = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
                .downcast_ref::<crate::RichDocArea>()
                .unwrap();
            (
                RichDocPdfStyle {
                    page_numbers: None,
                    text: area.query_core().text_style(),
                    direction: area.index.borrow().window_direction(),
                    field_labels: crate::rich_doc_area::field_text::current_labels(),
                    block_gap: area.index.borrow().block_gap(),
                    table_rule: area.table_rule_style.clone(),
                    ..style(LayoutDirection::Ltr)
                },
                area.object_renderer.borrow().clone(),
            )
        };
        let snapshot = RichDocPdfSnapshot::prepare(
            &model.borrow_untracked(),
            inputs,
            &EmbedRendererRegistry::new(),
            objects,
        )
        .unwrap();
        let live = handle
            .with_page_layout(|plan| {
                plan.pages()
                    .iter()
                    .map(|page| format!("{:?}", page.slices))
                    .collect::<Vec<_>>()
            })
            .unwrap();
        assert_eq!(live,snapshot.pages().iter().map(|page|format!("{:?}",page.slices)).collect::<Vec<_>>(),
            "actual editor and public exporter must retain identical original physical native fragments");
        let header_copies = snapshot
            .pages()
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|slice| {
                slice
                    .table_rows
                    .as_ref()
                    .is_some_and(|rows| rows.contains(&0))
                    || slice
                        .repeated_table_rows
                        .as_ref()
                        .is_some_and(|rows| rows.contains(&0))
            })
            .count();
        assert!(
            header_copies > 1,
            "actual original header repeats across physical table fragments"
        );
        assert!(live.len() >= 3);
        let stem = if rtl {
            "f2c-complex-rtl"
        } else {
            "f2c-complex-ltr"
        };
        let mut crops = Vec::new();
        for page in 0..live.len() {
            handle.scroll_to_page(page);
            h.tick_until_idle();
            let paper = {
                let rt = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = rt.arena();
                let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
                    .downcast_ref::<crate::RichDocArea>()
                    .unwrap();
                let crate::rich_doc_area::DocViewTransform::Paged(geometry) =
                    area.view_tx(area.layout_bounds.get().unwrap())
                else {
                    panic!("actual paged editor")
                };
                geometry.paper_rect(page).unwrap()
            };
            assert_eq!(
                paper.size,
                Size {
                    width: 300.0,
                    height: 190.0
                }
            );
            let crop = [
                paper.origin.x,
                paper.origin.y,
                paper.origin.x + 300.0,
                paper.origin.y + 190.0,
            ];
            assert!(
                crop[0] >= 0.0 && crop[1] >= 0.0 && crop[2] <= 340.0 && crop[3] <= 250.0,
                "visible original paper {crop:?}"
            );
            if let Some(root) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                let path = std::path::PathBuf::from(root).join(format!("{stem}-editor-{page}.png"));
                h.snapshot().write_png(&path);
            }
            crops.push(crop);
        }
        drop(h);
        drop(handle);
        drop(model);
        // Separate MAIN-window harness lifetimes: detached replay must not
        // replace the live editor's platform/observer context between scrolls.
        for page in 0..live.len() {
            let (_, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
                snapshot.content.clone(),
                page,
                Rect::new(13.0, 17.0, 300.0, 190.0),
                &format!("{stem}-native-{page}"),
            );
            assert!(ok);
        }
        let before = measured.get();
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default()
                    .with_title("Combined native editor parity")
                    .with_author("OpenApp")
                    .with_language(if rtl { "he" } else { "en" }),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert_eq!(
            measured.get(),
            before,
            "PDF replay cannot measure or rebuild retired live sources"
        );
        output(&format!("{stem}.pdf"), &bytes);
        output(&format!("{stem}.json"),&serde_json::to_vec_pretty(&serde_json::json!({
            "pages":live.len(),"editor_crops":crops,"native_crop":[13,17,313,207],"physical_slices":live,"header_copies":header_copies})).unwrap());
    });
}
#[test]
fn f2c_pdf_complex_ltr_editor_and_frozen_native_plan() {
    complex_editor_parity(false);
}
#[test]
fn f2c_pdf_complex_rtl_editor_and_frozen_native_plan() {
    complex_editor_parity(true);
}
