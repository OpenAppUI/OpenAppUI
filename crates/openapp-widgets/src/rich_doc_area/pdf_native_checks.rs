//! Native export, frozen-resource, writer and physical geometry witnesses.
use super::*;
use openapp_geo::LayoutDirection as Direction;
use openapp_model::CellAddr;
use openapp_paint::{Color, Paint, Stroke};
use openapp_text::{
    Affinity, BytePos, CellParagraph, DocAddress, DocCaret, DocSelection, ObjectMeasureCtx,
    PageRegionBinding, PageRegionRole, PageRegionSettings, PageSetup, ParagraphIndents,
    ParagraphPagination, ParagraphTabs, RegionParagraphContent, ResolvedDocAddress, RichStyle,
    StyledParagraphCell, StyledString, TabAlignment, TabLeader, TabStop,
};
use std::{any::Any, io::Write};
struct Object {
    measures: Rc<Cell<usize>>,
    paints: Rc<Cell<usize>>,
}
impl DocObjectRenderer for Object {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        Size {
            width: 22.0,
            height: 22.0,
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        rect: Rect<openapp_geo::space::Local>,
    ) {
        assert_eq!(payload.downcast_ref::<usize>(), Some(&731));
        assert_eq!(ctx.scale_factor, 1.0);
        if ctx.target == openapp_widget::PaintTarget::Print {
            assert_eq!(ctx.window_id(), None);
        }
        self.paints.set(self.paints.get() + 1);
        ctx.painter.push_layer(0.7);
        ctx.painter
            .fill_rrect(rect, 4.0, &Paint::Solid(Color::rgb(190, 40, 130)));
        ctx.painter.stroke_rrect(
            rect,
            4.0,
            &Paint::Solid(Color::rgb(40, 90, 150)),
            &Stroke::default(),
        );
        ctx.painter.pop_layer();
    }
}
fn style(direction: Direction) -> RichDocPdfStyle {
    RichDocPdfStyle {
        page_numbers: None,
        text: TextStyle::plain(12.0, Color::rgb(20, 30, 45)),
        computed: ComputedStyle::root_default(),
        theme: Theme::light(),
        direction,
        field_labels: Default::default(),
        block_gap: 8.0,
        table_rule: openapp_widget::HairlineStyle::new(),
    }
}
fn region(model: &mut RichDocModel, role: PageRegionRole, text: &str, link: &str) {
    let source = model
        .create_region(vec![{
            let mut sync_fixture = RegionParagraphContent::default();
            sync_fixture.text = StyledString::with_text(text, {
                let mut sync_fixture = RichStyle::default();
                sync_fixture.link = Some(link.into());
                sync_fixture
            });
            sync_fixture
        }])
        .unwrap();
    model
        .set_page_region(
            role,
            Some({
                let mut sync_fixture = PageRegionBinding::new(source);
                sync_fixture.settings = {
                    let mut sync_fixture = PageRegionSettings::default();
                    sync_fixture.edge_distance = 8.0;
                    sync_fixture.body_gap = 7.0;
                    sync_fixture
                };
                sync_fixture
            }),
        )
        .unwrap();
}
fn output(name: &str, bytes: &[u8]) {
    if let Some(root) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let root = std::path::PathBuf::from(root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(name), bytes).unwrap();
    }
}
fn fixture(direction: Direction) {
    openapp_widgets_testkit::on_main(move || {
        let measures = Rc::new(Cell::new(0));
        let paints = Rc::new(Cell::new(0));
        let snapshot = {
            let mut model = RichDocModel::new();
            assert!(model.set_page_setup(
                (PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(300.0)
                    .with_page_height(190.0)
                    .with_margin_top(25.0)
                    .with_margin_right(20.0)
                    .with_margin_bottom(25.0)
                    .with_margin_left(20.0)
                    .with_column_count(2)
                    .with_column_gap(10.0)
            ));
            let body = if direction == LayoutDirection::Rtl {
                "שלום PDF vector\t12.45"
            } else {
                "Frozen vector PDF\t12.45"
            };
            let id = model.push_paragraph(body, {
                let mut sync_fixture = RichStyle::default();
                sync_fixture.link = Some("https://example.com/body?x=1&y=2".into());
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
            model.insert_object(
                DocCaret {
                    block: 0,
                    pos: BytePos(body.len()),
                },
                Rc::new(731usize),
            );
            model.push_paragraph("مرحبا بالعالم — office ffi cafe\u{301}", RichStyle::plain());
            model.push_paragraph(
                "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda. "
                    .repeat(3)
                    .as_str(),
                RichStyle::plain(),
            );
            model.push_column_break();
            let table = model.block_count();
            model.push_table(3, 2);
            assert!(model.set_table_header_rows(table, 1));
            for r in 0..3 {
                for c in 0..2 {
                    let text = if r == 0 {
                        format!("Header {c}")
                    } else {
                        format!("Cell {r}:{c} native line\n").repeat(if r == 1 { 9 } else { 2 })
                    };
                    let mut para = {
                        let mut sync_fixture = CellParagraph::default();
                        sync_fixture.text = StyledString::with_text(text, {
                            let mut sync_fixture = RichStyle::default();
                            sync_fixture.link = Some(format!("https://example.com/cell/{r}/{c}"));
                            sync_fixture
                        });
                        sync_fixture.props = (openapp_text::ParagraphProps::default())
                            .with_pagination({
                                let mut sync_fixture = ParagraphPagination::default();
                                sync_fixture.orphan_lines = 2;
                                sync_fixture.widow_lines = 2;
                                sync_fixture
                            });
                        sync_fixture
                    };
                    if r == 1 && c == 0 {
                        para.text.insert_object(BytePos(5), Rc::new(731usize));
                    }
                    assert!(model.set_table_cell(table, CellAddr { row: r, col: c }, {
                        let mut sync_fixture = StyledParagraphCell::default();
                        sync_fixture.paras = vec![para];
                        sync_fixture
                    },));
                }
            }
            model.push_page_break();
            model.push_paragraph("Final physical page", RichStyle::plain());
            region(
                &mut model,
                PageRegionRole::Header,
                "Frozen header",
                "https://example.com/header",
            );
            region(
                &mut model,
                PageRegionRole::Footer,
                "Frozen footer",
                "https://example.com/footer",
            );
            let registry = EmbedRendererRegistry::new();
            let renderer = Rc::new(Object {
                measures: measures.clone(),
                paints: paints.clone(),
            });
            RichDocPdfSnapshot::prepare(&model, style(direction), &registry, Some(renderer))
                .unwrap()
        };
        assert!(snapshot.pages().len() >= 3);
        assert!(
            snapshot.unresolved_codepoints().is_empty(),
            "{:?}",
            snapshot.unresolved_codepoints()
        );
        let measured = measures.get();
        assert_eq!(
            measured, 2,
            "one original measurement for each body/cell object"
        );
        let name = if direction == LayoutDirection::Rtl {
            "rtl"
        } else {
            "ltr"
        };
        for page in 0..snapshot.pages().len() {
            let (_, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
                snapshot.content.clone(),
                page,
                Rect::new(13.0, 17.0, 300.0, 190.0),
                &format!("f2-{name}-native-{page}"),
            );
            assert!(ok);
        }
        let mut bytes = Vec::new();
        let metadata = PdfMetadata::default()
            .with_title("Frozen native document")
            .with_author("OpenApp")
            .with_subject("Shared content parity")
            .with_keywords("native, vector, PDF")
            .with_creator("OpenApp tests")
            .with_language(if direction == LayoutDirection::Rtl {
                "he"
            } else {
                "en"
            });
        let report = snapshot
            .write(
                &mut bytes,
                &metadata,
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert_eq!(report.pages, snapshot.pages().len());
        assert!(bytes.starts_with(b"%PDF-"));
        assert_eq!(
            measures.get(),
            measured,
            "export and raster replay must never remeasure frozen objects"
        );
        assert!(paints.get() > 0);
        output(&format!("f2-{name}.pdf"), &bytes);
        let fragments: Vec<_> = snapshot
            .pages()
            .iter()
            .map(|page| {
                page.slices
                    .iter()
                    .map(|slice| {
                        format!(
                            "{:?}:{}:{}:{}",
                            slice.block, slice.column, slice.first_line, slice.line_count
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        output(
            &format!("f2-{name}-fragments.txt"),
            format!("{fragments:#?}").as_bytes(),
        );
    });
}
#[test]
fn f2_pdf_frozen_native_ltr_pages_links_objects() {
    fixture(LayoutDirection::Ltr);
}
#[test]
fn f2_pdf_frozen_native_rtl_pages_links_objects() {
    fixture(LayoutDirection::Rtl);
}
#[test]
fn f2_pdf_explicit_font_policy_rejects_before_transport() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        let source="missing \u{0378} \u{16a70} \u{1e4d0} \u{10d40} \u{11380} \u{16d40} \u{16ea0} \u{1e6c0} \u{323b0} \u{f0000} \u{10fffd}";
        model.push_paragraph(source, RichStyle::plain());
        let snapshot = RichDocPdfSnapshot::prepare(
            &model,
            style(LayoutDirection::Ltr),
            &EmbedRendererRegistry::new(),
            None,
        )
        .unwrap();
        assert!(
            !snapshot.unresolved_codepoints().is_empty()
                || snapshot
                    .font_families()
                    .iter()
                    .any(|name| is_placeholder_font(name)),
            "native corpus needs either missing glyphs or a placeholder face: {:?}",
            snapshot.font_families()
        );
        let mut bytes = Vec::new();
        let error = snapshot
            .write(
                &mut bytes,
                &Default::default(),
                Default::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap_err();
        assert!(matches!(
            error,
            RichDocPdfError::UnresolvedGlyphs(_) | RichDocPdfError::PlaceholderFonts(_)
        ));
        assert!(bytes.is_empty());
        snapshot
            .write(
                &mut bytes,
                &Default::default(),
                Default::default(),
                PdfFontPolicy::PreserveScreenLayout,
            )
            .unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
    });
}
struct Broken {
    remaining: usize,
    flush_failure: bool,
}
impl Write for Broken {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "original native writer failure",
            ));
        }
        let count = data.len().min(self.remaining);
        self.remaining -= count;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.flush_failure {
            Err(io::Error::other("original native flush failure"))
        } else {
            Ok(())
        }
    }
}
#[test]
fn f2_pdf_native_transport_preserves_original_write_and_flush_errors() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("transport proof", RichStyle::plain());
        let snapshot = RichDocPdfSnapshot::prepare(
            &model,
            style(LayoutDirection::Ltr),
            &EmbedRendererRegistry::new(),
            None,
        )
        .unwrap();
        for (remaining, flush_failure, message) in [
            (120, false, "original native writer failure"),
            (usize::MAX, true, "original native flush failure"),
        ] {
            let error = snapshot
                .write(
                    &mut Broken {
                        remaining,
                        flush_failure,
                    },
                    &Default::default(),
                    Default::default(),
                    PdfFontPolicy::RejectUnresolved,
                )
                .unwrap_err();
            let RichDocPdfError::Output(PdfError::Io(error)) = error else {
                panic!("wrong error: {error:?}")
            };
            assert_eq!(error.to_string(), message);
        }
    });
}

#[derive(Clone, Copy)]
enum AssetKind {
    Image,
    Fraction,
}
struct Assets {
    image: openapp_paint::Image,
    numerator: openapp_paint::RecordedParagraph,
    denominator: openapp_paint::RecordedParagraph,
    measures: Rc<Cell<usize>>,
}
impl DocObjectRenderer for Assets {
    fn measure(&self, payload: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        match payload.downcast_ref::<AssetKind>().unwrap() {
            AssetKind::Image => Size {
                width: 22.0,
                height: 22.0,
            },
            AssetKind::Fraction => Size {
                width: 42.0,
                height: 34.0,
            },
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        rect: Rect<openapp_geo::space::Local>,
    ) {
        use openapp_geo::space::Point;
        if ctx.target == openapp_widget::PaintTarget::Print {
            assert_eq!(ctx.window_id(), None);
            assert_eq!(ctx.scale_factor, 1.0);
        }
        match payload.downcast_ref::<AssetKind>().unwrap() {
            AssetKind::Image => ctx.painter.draw_image(&self.image, rect),
            AssetKind::Fraction => {
                ctx.painter
                    .draw_paragraph(&self.numerator, Point::new(0.0, 0.0));
                ctx.painter.fill_rect(
                    Rect::new(0.0, 16.0, 42.0, 0.8),
                    &Paint::Solid(Color::rgb(25, 30, 40)),
                );
                ctx.painter
                    .draw_paragraph(&self.denominator, Point::new(14.0, 19.0));
            }
        }
    }
}
#[test]
fn f2_pdf_owned_images_and_fraction_programs_remain_native_in_body_and_cells() {
    openapp_widgets_testkit::on_main(|| {
        let measured = Rc::new(Cell::new(0));
        let snapshot = {
            let engine = openapp_text::TextLayoutEngine::new();
            let base = TextStyle::plain(11.0, Color::rgb(25, 30, 40));
            let image = openapp_paint::Image::from_encoded_bytes(
                &openapp_paint::test_support::fixtures::quad_png_bytes([
                    [20, 180, 80, 255],
                    [240, 160, 15, 255],
                    [45, 80, 210, 255],
                    [210, 35, 90, 255],
                ]),
            )
            .unwrap();
            let renderer = Rc::new(Assets {
                image,
                numerator: engine
                    .layout("x² + y²", &base, f32::INFINITY, LayoutDirection::Ltr)
                    .recorded(),
                denominator: engine
                    .layout("z²", &base, f32::INFINITY, LayoutDirection::Ltr)
                    .recorded(),
                measures: measured.clone(),
            });
            let mut model = RichDocModel::new();
            assert!(model.set_page_setup(
                (PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(300.0)
                    .with_page_height(190.0)
                    .with_margin_top(20.0)
                    .with_margin_right(20.0)
                    .with_margin_bottom(20.0)
                    .with_margin_left(20.0)
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            let text = "Owned body assets ";
            model.push_paragraph(text, RichStyle::plain());
            let (caret, _) = model.insert_object(
                DocCaret {
                    block: 0,
                    pos: BytePos(text.len()),
                },
                Rc::new(AssetKind::Image),
            );
            model.insert_object(caret, Rc::new(AssetKind::Fraction));
            let table = model.block_count();
            model.push_table(1, 1);
            let mut text = StyledString::with_text("Owned cell assets ", RichStyle::plain());
            text.insert_object(BytePos(text.as_str().len()), Rc::new(AssetKind::Image));
            text.insert_object(BytePos(text.as_str().len()), Rc::new(AssetKind::Fraction));
            assert!(model.set_table_cell(table, CellAddr { row: 0, col: 0 }, {
                let mut sync_fixture = StyledParagraphCell::default();
                sync_fixture.paras = vec![{
                    let mut sync_fixture = CellParagraph::default();
                    sync_fixture.text = text;
                    sync_fixture
                }];
                sync_fixture
            }));
            RichDocPdfSnapshot::prepare(
                &model,
                style(LayoutDirection::Ltr),
                &EmbedRendererRegistry::new(),
                Some(renderer),
            )
            .unwrap()
        };
        assert_eq!(snapshot.pages().len(), 1);
        assert_eq!(measured.get(), 4);
        let (_, ok) = crate::rich_doc_area::content::render_snapshot_for_test(
            snapshot.content.clone(),
            0,
            Rect::new(13.0, 17.0, 300.0, 190.0),
            "f2-assets-native-0",
        );
        assert!(ok);
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default().with_title("Owned image and native fraction"),
                Default::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert_eq!(
            measured.get(),
            4,
            "export must retain the measured original assets and font programs"
        );
        output("f2-assets.pdf", &bytes);
    });
}
struct PointSquare;
impl openapp_text::DocEmbedRenderer for PointSquare {
    fn measure(&self, _: &dyn Any, _: f32) -> f32 {
        72.0
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: Rect<openapp_geo::space::Local>,
    ) {
        assert_eq!(ctx.target, openapp_widget::PaintTarget::Print);
        assert_eq!(ctx.window_id(), None);
        assert_eq!(ctx.scale_factor, 1.0);
        ctx.painter.fill_rect(
            Rect::new(0.0, 0.0, 72.0, 72.0),
            &Paint::Solid(Color::rgb(0, 0, 0)),
        );
    }
}
#[test]
fn f2_pdf_typographic_points_and_links_are_independent_of_native_raster_dpi() {
    openapp_widgets_testkit::on_main(|| {
        let snapshot = {
            let mut model = RichDocModel::new();
            assert!(model.set_page_setup(
                (PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(612.0)
                    .with_page_height(792.0)
                    .with_margin_top(72.0)
                    .with_margin_right(72.0)
                    .with_margin_bottom(72.0)
                    .with_margin_left(72.0)
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            model.push_paragraph("A one-inch native square", RichStyle::plain());
            model.push_embed(Rc::new(()));
            region(
                &mut model,
                PageRegionRole::Footer,
                "Physical footer link",
                "https://example.com/physical-footer",
            );
            let mut registry = EmbedRendererRegistry::new();
            registry.set_fallback(PointSquare);
            RichDocPdfSnapshot::prepare(&model, style(LayoutDirection::Ltr), &registry, None)
                .unwrap()
        };
        assert_eq!(
            snapshot.page_size(),
            Size {
                width: 612.0,
                height: 792.0
            }
        );
        assert_eq!(snapshot.pages().len(), 1);
        for dpi in [72.0, 288.0] {
            let bytes = snapshot
                .to_bytes(
                    &PdfMetadata::default().with_title("Physical point units"),
                    PdfOptions::default().with_raster_dpi(dpi),
                    PdfFontPolicy::RejectUnresolved,
                )
                .unwrap();
            output(&format!("f2-physical-dpi{}.pdf", dpi as u32), &bytes);
        }
    });
}

#[test]
fn f2_pdf_real_font_fallback_is_retained_and_reported() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("real font fallback", RichStyle::plain());
        let mut inputs = style(LayoutDirection::Ltr);
        inputs.text.font_family = "OpenAppDefinitelyMissingFamilyForPdf".into();
        let snapshot =
            RichDocPdfSnapshot::prepare(&model, inputs, &EmbedRendererRegistry::new(), None)
                .unwrap();
        assert!(!snapshot.font_families().is_empty());
        assert!(snapshot
            .font_families()
            .iter()
            .all(|name| name != "OpenAppDefinitelyMissingFamilyForPdf"));
        assert!(snapshot.unresolved_codepoints().is_empty());
        assert!(snapshot
            .to_bytes(
                &Default::default(),
                Default::default(),
                PdfFontPolicy::RejectUnresolved
            )
            .unwrap()
            .starts_with(b"%PDF-"));
    });
}

#[path = "pdf_fidelity_checks.rs"]
mod fidelity_checks;

#[path = "pdf_unit_mapping_checks.rs"]
mod unit_mapping_checks;

#[test]
fn cowriter_relative_localized_pdf_and_soft_hyphen_use_frozen_native_content() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            AnchorGravity, DocFieldLabels, DocPageReferenceDisplay, DocTextEdit, NumberStyle,
        };
        let snapshot = {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "Target");
            assert!(model.set_page_setup(
                (PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(260.0)
                    .with_page_height(500.0)
                    .with_margin_top(54.0)
                    .with_margin_bottom(54.0)
                    .with_margin_left(54.0)
                    .with_margin_right(54.0)
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            let address = |model: &RichDocModel, block, pos| {
                model
                    .address_of(ResolvedDocAddress::Document {
                        caret: DocCaret {
                            block,
                            pos: BytePos(pos),
                        },
                        affinity: Affinity::Downstream,
                    })
                    .unwrap()
            };
            let target = model
                .create_anchor(address(&model, 0, 0), AnchorGravity::Before)
                .unwrap();
            model.push_paragraph("", RichStyle::plain());
            let at = address(&model, 1, 0);
            model
                .insert_page_reference_selection(
                    DocSelection::new(at).with_anchor(None),
                    target,
                    DocPageReferenceDisplay::Relative,
                    None,
                )
                .unwrap();
            model.push_paragraph("co\u{ad}operate", RichStyle::plain());
            // Keep full localized captions within the physical column while
            // narrowing ONLY this native paragraph to the real SHY budget.
            model.set_paragraph_props(
                2,
                (openapp_text::ParagraphProps::default()).with_indents({
                    let mut sync_fixture = ParagraphIndents::default();
                    sync_fixture.right = 80.0;
                    sync_fixture
                }),
            );
            model.push_page_break();
            let block = model.block_count();
            model.push_paragraph("See ", RichStyle::plain());
            let at = address(&model, block, 4);
            model
                .insert_page_reference_selection(
                    DocSelection::new(at).with_anchor(None),
                    target,
                    DocPageReferenceDisplay::Relative,
                    Some(NumberStyle::UpperRoman),
                )
                .unwrap();
            let region = model
                .create_region(vec![RegionParagraphContent::default()])
                .unwrap();
            for role in [PageRegionRole::Header, PageRegionRole::Footer] {
                model
                    .set_page_region(
                        role,
                        Some({
                            let mut sync_fixture = PageRegionBinding::new(region);
                            sync_fixture.settings = Default::default();
                            sync_fixture
                        }),
                    )
                    .unwrap();
            }
            let at = model
                .address_of(ResolvedDocAddress::Region {
                    region,
                    paragraph: 0,
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            model
                .insert_page_reference_selection(
                    DocSelection::new(at).with_anchor(None),
                    target,
                    DocPageReferenceDisplay::Relative,
                    None,
                )
                .unwrap();
            let mut inputs = style(LayoutDirection::Ltr);
            inputs.text.font_family = "Arial".into();
            inputs.text.font_size = 16.0;
            inputs.field_labels =
                DocFieldLabels::new("ci-dessus", "ci-dessous", "à la page {page}").unwrap();
            let frozen =
                RichDocPdfSnapshot::prepare(&model, inputs, &EmbedRendererRegistry::new(), None)
                    .unwrap();
            // Source and current native owners may change/drop after capture.
            model
                .edit_text(
                    DocSelection::new(at).with_anchor(None),
                    DocTextEdit::Insert("new source "),
                )
                .unwrap();
            frozen
        };
        assert_eq!(snapshot.pages().len(), 2);
        for page in 0..2 {
            let (_, painted) = crate::rich_doc_area::content::render_snapshot_for_test(
                snapshot.content.clone(),
                page,
                Rect::new(0.0, 0.0, 260.0, 500.0),
                &format!("g169-g171-frozen-native-fr-{page}"),
            );
            assert!(painted);
        }
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default()
                    .with_title("G169 G171 original source and relative phrases"),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        output("g169-g171-frozen-native-fr.pdf", &bytes);
    });
}

#[test]
fn cowriter_relative_repeated_original_header_paints_both_same_page_column_labels_in_pdf() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{AnchorGravity, DocPageReferenceDisplay};
        let snapshot = {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "body");
            model.push_table(8, 1);
            assert!(model.set_table_header_rows(1, 1));
            for row in 0..8 {
                assert!(model.set_table_cell(
                    1,
                    CellAddr::new(row, 0),
                    StyledParagraphCell::with_text(
                        if row == 1 { "target" } else { "row" },
                        RichStyle::plain()
                    )
                ));
                assert!(model.resize_row(1, row, 40.0));
            }
            let address = |model: &RichDocModel, row| {
                model
                    .address_of(ResolvedDocAddress::Cell {
                        caret: openapp_text::CellCaret::new(1, row, 0, BytePos(0)),
                        affinity: Affinity::Downstream,
                    })
                    .unwrap()
            };
            let target = model
                .create_anchor(address(&model, 1), AnchorGravity::Before)
                .unwrap();
            let at = address(&model, 0);
            model
                .insert_page_reference_selection(
                    DocSelection::new(at).with_anchor(None),
                    target,
                    DocPageReferenceDisplay::Relative,
                    None,
                )
                .unwrap();
            assert!(model.set_page_setup(
                (PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(500.0)
                    .with_page_height(260.0)
                    .with_margin_top(20.0)
                    .with_margin_bottom(20.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0)
                    .with_column_count(2)
                    .with_column_gap(20.0)
            ));
            let mut inputs = style(LayoutDirection::Ltr);
            inputs.text.font_size = 16.0;
            let frozen =
                RichDocPdfSnapshot::prepare(&model, inputs, &EmbedRendererRegistry::new(), None)
                    .unwrap();
            assert!(frozen.pages()[0]
                .slices
                .iter()
                .any(|slice| slice.column == 1 && slice.repeated_table_rows.is_some()));
            frozen
        };
        let (_, painted) = crate::rich_doc_area::content::render_snapshot_for_test(
            snapshot.content.clone(),
            0,
            Rect::new(0.0, 0.0, 500.0, 260.0),
            "g171-relative-original-columns",
        );
        assert!(painted);
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default()
                    .with_title("G171 one source header two native column occurrences"),
                Default::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        output("g171-relative-original-columns.pdf", &bytes);
    });
}

#[test]
fn g185_internal_reference_pdf_annotations_use_actual_native_page_and_units() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{DocFieldInteraction, DocPageReferenceOptions};
        let mut model = RichDocModel::new();
        assert!(model.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(400.0)
                .with_page_height(320.0)
                .with_margin_top(30.0)
                .with_margin_right(30.0)
                .with_margin_bottom(30.0)
                .with_margin_left(30.0)
                .with_column_count(1)
                .with_column_gap(0.0)
        ));
        model.insert_text(DocCaret::start(), "Reference ");
        let target_block = model
            .push_stored_paragraph(
                StyledString::with_text("Destination text", RichStyle::plain()),
                (openapp_text::ParagraphProps::default()).with_pagination({
                    let mut sync_fixture = ParagraphPagination::default();
                    sync_fixture.page_break_before = true;
                    sync_fixture
                }),
                Default::default(),
            )
            .unwrap();
        let target = DocAddress::Document {
            block: target_block,
            pos: BytePos(3),
            affinity: Affinity::Downstream,
        };
        let anchor = model
            .create_bookmark("Rename-safe original", target)
            .unwrap();
        let source = DocAddress::Document {
            block: model.block(0).id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        let (_, object) = model
            .insert_page_reference_with_options(
                DocSelection::new(source).with_anchor(None),
                anchor,
                {
                    let mut value = DocPageReferenceOptions::default();
                    value.interaction = DocFieldInteraction::Hyperlink;
                    value
                },
            )
            .unwrap();
        let registry = EmbedRendererRegistry::new();
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        let base = openapp_text::TextStyle::plain(14.0, Color::rgb(0, 0, 0));
        index
            .prepare_pages(
                &model,
                &base,
                &mut pages,
                model.page_setup(),
                Some(&registry),
                None,
            )
            .unwrap();
        let fields = pages.prepared_fields(0..pages.pages().len()).unwrap();
        let payload = model.object_at_address(source).unwrap().1;
        let destination = fields
            .first_original_field(source, object, &payload)
            .unwrap()
            .destination()
            .unwrap();
        assert_eq!(destination.page(), 1);
        assert!(destination.point().x > 30.0);
        assert!(destination.point().y >= 30.0 && destination.point().y < 100.0);
        let partial = pages.prepared_fields(0..1).unwrap();
        assert!(
            partial
                .first_original_field(source, object, &payload)
                .unwrap()
                .destination()
                .is_none(),
            "range export must not emit dangling links to omitted pages"
        );
        let snapshot =
            RichDocPdfSnapshot::prepare(&model, style(LayoutDirection::Ltr), &registry, None)
                .unwrap()
                .with_points_per_unit(0.75)
                .unwrap();
        assert_eq!(snapshot.pages().len(), 2);
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default().with_title("G185 native internal reference"),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        let ascii = String::from_utf8_lossy(&bytes);
        assert!(
            ascii.contains("/Dest"),
            "native PDF must contain an internal destination annotation"
        );
        assert!(
            !ascii.contains("/URI"),
            "a PAGEREF hyperlink is not an external URL fragment"
        );
        output("g185-internal-reference-075.pdf", &bytes);
        model
            .set_page_reference_options(source, Default::default())
            .unwrap();
        let plain =
            RichDocPdfSnapshot::prepare(&model, style(LayoutDirection::Ltr), &registry, None)
                .unwrap()
                .to_bytes(
                    &PdfMetadata::default(),
                    PdfOptions::default(),
                    PdfFontPolicy::RejectUnresolved,
                )
                .unwrap();
        assert!(
            !String::from_utf8_lossy(&plain).contains("/Dest"),
            "Plain remains the old noninteractive field contract"
        );
    });
}

#[test]
fn g187_native_link_underline_off_matches_plain_ink_and_preserves_pdf_link() {
    openapp_widgets_testkit::on_main(|| {
        let mut linked = RichDocModel::new();
        let block = linked.push_paragraph("Native Link", {
            let mut sync_fixture = RichStyle::default();
            sync_fixture.link = Some("https://example.com/g187".into());
            sync_fixture.color = Some(Color::rgb(20, 30, 45));
            sync_fixture
        });
        let selection = DocSelection::new(DocAddress::Document {
            block,
            pos: BytePos(11),
            affinity: Affinity::Downstream,
        })
        .with_anchor(Some(DocAddress::Document {
            block,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        }));
        let registry = EmbedRendererRegistry::new();
        let on = RichDocPdfSnapshot::prepare(&linked, style(LayoutDirection::Ltr), &registry, None)
            .unwrap();
        assert_eq!(
            linked.edit_runs(
                selection,
                openapp_text::RunEdit::absolute_flag(openapp_text::RunFormat::Underline, false)
            ),
            Some(true)
        );
        let off =
            RichDocPdfSnapshot::prepare(&linked, style(LayoutDirection::Ltr), &registry, None)
                .unwrap();
        let mut plain = linked.clone();
        plain.edit_runs(selection, openapp_text::RunEdit::Link(None));
        let ordinary =
            RichDocPdfSnapshot::prepare(&plain, style(LayoutDirection::Ltr), &registry, None)
                .unwrap();
        let raster = |snapshot: &RichDocPdfSnapshot, name: &str| {
            let (frame, painted) = crate::rich_doc_area::content::render_snapshot_for_test(
                snapshot.content.clone(),
                0,
                Rect::new(13.0, 17.0, 300.0, 190.0),
                name,
            );
            assert!(painted);
            frame
        };
        let on_frame = raster(&on, "g187-link-underline-on");
        let off_frame = raster(&off, "g187-link-underline-off");
        let plain_frame = raster(&ordinary, "g187-plain-control");
        assert_ne!(
            on_frame, off_frame,
            "actual default link underline contributes native ink"
        );
        assert_eq!(
            off_frame, plain_frame,
            "explicit Off uses the existing native decoration path"
        );
        let bytes = off
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("https://example.com/g187"));
        output("g187-underline-off-live-link.pdf", &bytes);
    });
}

#[test]
fn g198_native_variable_paper_pdf_freezes_actual_section_shapes() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{DocSectionBreak, DocSectionProperties, DocSectionRegionChoice};
        let snapshot = {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "first physical paper");
            let second = model.push_paragraph("second wider physical paper", RichStyle::plain());
            let setup = (openapp_text::PageSetup::default())
                .with_page_width(300.0)
                .with_page_height(200.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0);
            assert!(model.set_page_setup(setup.clone()));
            let region = model
                .create_region(vec![{
                    let mut sync_fixture = RegionParagraphContent::default();
                    sync_fixture.text = StyledString::with_text(
                        "native linked header words wrap at the current section width",
                        RichStyle::plain(),
                    );
                    sync_fixture
                }])
                .unwrap();
            let binding = {
                let mut sync_fixture = PageRegionBinding::new(region);
                sync_fixture.settings = {
                    let mut sync_fixture = PageRegionSettings::default();
                    sync_fixture.edge_distance = 3.0;
                    sync_fixture.body_gap = 3.0;
                    sync_fixture
                };
                sync_fixture
            };
            model
                .set_page_region(PageRegionRole::Header, Some(binding))
                .unwrap();
            let mut next = setup;
            next.page_width = 500.0;
            next.page_height = 260.0;
            model
                .create_section(
                    DocAddress::Document {
                        block: second,
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                    },
                    {
                        let mut sync_fixture = DocSectionProperties::default();
                        sync_fixture.break_kind = DocSectionBreak::NextPage;
                        sync_fixture.page_setup = next;
                        sync_fixture.regions = [
                            DocSectionRegionChoice::Previous {
                                settings: Some({
                                    let mut sync_fixture = PageRegionSettings::default();
                                    sync_fixture.edge_distance = 5.0;
                                    sync_fixture.body_gap = 2.0;
                                    sync_fixture
                                }),
                            },
                            DocSectionRegionChoice::Blank,
                        ];
                        sync_fixture
                    },
                )
                .unwrap();
            let snapshot = RichDocPdfSnapshot::prepare(
                &model,
                style(LayoutDirection::Ltr),
                &EmbedRendererRegistry::new(),
                None,
            )
            .unwrap();
            assert_eq!(snapshot.pages().len(), 2);
            let a = snapshot.pages()[0]
                .region_layout(PageRegionRole::Header)
                .unwrap();
            let b = snapshot.pages()[1]
                .region_layout(PageRegionRole::Header)
                .unwrap();
            assert_eq!(a.0, b.0);
            assert_eq!(a.1.size.width, 260.0);
            assert_eq!(b.1.size.width, 460.0);
            assert_eq!(b.1.origin.y, 5.0);
            snapshot
        };
        assert_eq!(
            snapshot.page_size_at(0),
            Some(Size {
                width: 300.0,
                height: 200.0
            })
        );
        assert_eq!(
            snapshot.page_size_at(1),
            Some(Size {
                width: 500.0,
                height: 260.0
            })
        );
        assert!(
            matches!(
                snapshot.clone().with_points_per_unit(f32::MAX / 400.0),
                Err(RichDocPdfError::InvalidPhysicalScale)
            ),
            "scale must validate the larger later paper too"
        );
        for page in 0..2 {
            let size = snapshot.page_size_at(page).unwrap();
            let (_, painted) = crate::rich_doc_area::content::render_snapshot_for_test(
                snapshot.content.clone(),
                page,
                Rect::new(0.0, 0.0, size.width, size.height),
                &format!("g198-variable-paper-{page}"),
            );
            assert!(painted);
        }
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        let ascii = String::from_utf8_lossy(&bytes);
        assert!(ascii.contains("/MediaBox"));
        output("g198-variable-papers.pdf", &bytes);
    });
}
#[test]
fn g195_native_fields_repeat_at_distinct_column_wrap_contexts() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{DocFieldKind, PageColumn, PageColumns};
        let mut model = RichDocModel::new();
        model.push_table(16, 1);
        assert!(model.set_table_header_rows(0, 1));
        for row in 0..16 {
            assert!(model.set_table_cell(
                0,
                CellAddr::new(row, 0),
                StyledParagraphCell::with_text(
                    if row == 0 { "header " } else { "original row" },
                    RichStyle::plain()
                )
            ));
            assert!(model.resize_row(0, row, 40.0));
        }
        let at = model
            .address_of(ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(0, 0, 0, BytePos(0)),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        model
            .insert_field_selection(
                DocSelection::new(at).with_anchor(None),
                DocFieldKind::PageNumber,
            )
            .unwrap();
        assert!(model.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_page_width(320.0)
                .with_page_height(260.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(2)
                .with_column_gap(20.0)
                .with_columns(PageColumns::Explicit(
                    vec![PageColumn::new(80.0, 20.0), PageColumn::new(180.0, 0.0)].into()
                ))
        ));
        let snapshot = RichDocPdfSnapshot::prepare(
            &model,
            style(LayoutDirection::Ltr),
            &EmbedRendererRegistry::new(),
            None,
        )
        .unwrap();
        assert!(snapshot.pages()[0]
            .slices
            .iter()
            .any(|slice| slice.column == 1 && slice.repeated_table_rows.is_some()));
        let (_, painted) = crate::rich_doc_area::content::render_snapshot_for_test(
            snapshot.content.clone(),
            0,
            Rect::new(0.0, 0.0, 320.0, 260.0),
            "g195-unequal-field-contexts",
        );
        assert!(painted);
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default(),
                Default::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        output("g195-unequal-field-contexts.pdf", &bytes);
    });
}

#[test]
fn g240_first_occurrence_and_g241_dormant_activation_use_frozen_native_pdf() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            DocSectionBlankRegions, DocSectionBreak, DocSectionFirstRegionPage,
            DocSectionProperties, DocSectionRegionChoice, PageRegionActivation, PageRegionOverride,
            PageRegionVariant,
        };
        for first_paper in [false, true] {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "Original before");
            let after = model.push_paragraph("Original after", RichStyle::plain());
            let setup = (openapp_text::PageSetup::default())
                .with_page_width(400.0)
                .with_page_height(300.0)
                .with_margin_top(30.0)
                .with_margin_bottom(25.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0);
            assert!(model.set_page_setup(setup.clone()));
            let first = model
                .create_region(vec![{
                    let mut sync_fixture = RegionParagraphContent::default();
                    sync_fixture.text = StyledString::with_text("First header", RichStyle::plain());
                    sync_fixture
                }])
                .unwrap();
            let ordinary = model
                .create_region(vec![{
                    let mut sync_fixture = RegionParagraphContent::default();
                    sync_fixture.text =
                        StyledString::with_text("Ordinary header", RichStyle::plain());
                    sync_fixture
                }])
                .unwrap();
            let bind = |region| {
                let mut sync_fixture = PageRegionBinding::new(region);
                sync_fixture.settings = {
                    let mut sync_fixture = PageRegionSettings::default();
                    sync_fixture.edge_distance = 5.0;
                    sync_fixture.body_gap = 2.0;
                    sync_fixture
                };
                sync_fixture
            };
            let mut properties = {
                let mut sync_fixture = DocSectionProperties::default();
                sync_fixture.page_setup = setup;
                sync_fixture.break_kind = DocSectionBreak::OddPage;
                sync_fixture.first_region_page = if first_paper {
                    DocSectionFirstRegionPage::FirstPaper
                } else {
                    Default::default()
                };
                sync_fixture.blank_regions = DocSectionBlankRegions::SuppressAutomaticPadding;
                sync_fixture
            };
            properties.regions[0] = DocSectionRegionChoice::Bound(bind(ordinary));
            properties.region_variants[0][0] = DocSectionRegionChoice::Bound(bind(first));
            model
                .create_section(
                    DocAddress::Document {
                        block: after,
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                    },
                    properties,
                )
                .unwrap();
            let snapshot = RichDocPdfSnapshot::prepare(
                &model,
                style(openapp_geo::LayoutDirection::Ltr),
                &EmbedRendererRegistry::new(),
                None,
            )
            .unwrap()
            .with_points_per_unit(0.75)
            .unwrap();
            assert_eq!(snapshot.pages().len(), 3);
            assert!(snapshot.pages()[1].is_automatic_padding());
            assert!(snapshot.pages()[1]
                .region_layout(PageRegionRole::Header)
                .is_none());
            assert_eq!(
                snapshot.pages()[2]
                    .region_layout(PageRegionRole::Header)
                    .unwrap()
                    .0,
                if first_paper { ordinary } else { first }
            );
            let bytes = snapshot
                .to_bytes(
                    &PdfMetadata::default(),
                    Default::default(),
                    PdfFontPolicy::RejectUnresolved,
                )
                .unwrap();
            output(
                if first_paper {
                    "g240-first-paper.pdf"
                } else {
                    "g240-first-content.pdf"
                },
                &bytes,
            );
        }
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "Dormant source control");
        assert!(model.set_page_setup(
            (openapp_text::PageSetup::default())
                .with_page_width(400.0)
                .with_page_height(300.0)
        ));
        let ordinary = model
            .create_region(vec![{
                let mut sync_fixture = RegionParagraphContent::default();
                sync_fixture.text = StyledString::with_text("Ordinary header", RichStyle::plain());
                sync_fixture
            }])
            .unwrap();
        let dormant = model
            .create_region(vec![{
                let mut sync_fixture = RegionParagraphContent::default();
                sync_fixture.text =
                    StyledString::with_text("Dormant first header", RichStyle::plain());
                sync_fixture
            }])
            .unwrap();
        let bind = |region| {
            let mut sync_fixture = PageRegionBinding::new(region);
            sync_fixture.settings = {
                let mut sync_fixture = PageRegionSettings::default();
                sync_fixture.edge_distance = 5.0;
                sync_fixture.body_gap = 2.0;
                sync_fixture
            };
            sync_fixture
        };
        model
            .set_page_region(PageRegionRole::Header, Some(bind(ordinary)))
            .unwrap();
        model
            .set_page_region_override(
                PageRegionVariant::First,
                PageRegionRole::Header,
                PageRegionOverride::Bound(bind(dormant)),
            )
            .unwrap();
        for active in [false, true] {
            assert!(model.set_page_region_activation({
                let mut sync_fixture = PageRegionActivation::default();
                sync_fixture.first = Some(active);
                sync_fixture.even = None;
                sync_fixture
            }));
            assert!(model.page_region_sources().contains(&dormant));
            let snapshot = RichDocPdfSnapshot::prepare(
                &model,
                style(openapp_geo::LayoutDirection::Ltr),
                &EmbedRendererRegistry::new(),
                None,
            )
            .unwrap()
            .with_points_per_unit(0.75)
            .unwrap();
            assert_eq!(snapshot.pages().len(), 1);
            assert_eq!(
                snapshot.pages()[0]
                    .region_layout(PageRegionRole::Header)
                    .unwrap()
                    .0,
                if active { dormant } else { ordinary }
            );
            let bytes = snapshot
                .to_bytes(
                    &PdfMetadata::default(),
                    Default::default(),
                    PdfFontPolicy::RejectUnresolved,
                )
                .unwrap();
            output(
                if active {
                    "g241-enabled.pdf"
                } else {
                    "g241-dormant.pdf"
                },
                &bytes,
            );
        }
    });
}

#[cfg(feature = "pdf")]
#[test]
fn g259_detached_native_notes_pdf_retains_vector_text_marks_and_link_destination() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{DocNoteKind, DocSelection};
        let content = |text: &str| {
            vec![RegionParagraphContent::default()
                .with_text(StyledString::with_text(text, RichStyle::plain()))]
        };
        let setup = || {
            PageSetup::default()
                .with_page_width(340.0)
                .with_page_height(220.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
        };
        let body = |model: &RichDocModel, byte| {
            DocSelection::new(DocAddress::Document {
                block: model.paragraph(0).id(),
                pos: BytePos(byte),
                affinity: Affinity::Downstream,
            })
        };
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "NOTE_BODY native reference");
        assert!(model.set_page_setup(setup()));
        let at = body(&model, 10);
        let text = (0..30)
            .map(|i| format!("NOTE_LINE_{i:02} original native text"))
            .collect::<Vec<_>>()
            .join("\n");
        let (_, source) = model
            .insert_note(at, DocNoteKind::Footnote, content(&text))
            .unwrap();
        let at = body(&model, 0);
        model
            .insert_note(
                at,
                DocNoteKind::Endnote,
                content("ENDNOTE_ORIGINAL native terminal text"),
            )
            .unwrap();
        let style = RichDocPdfStyle::from_theme(Theme::light())
            .text(TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)))
            .computed(ComputedStyle::root_default())
            .direction(openapp_geo::LayoutDirection::Ltr)
            .block_gap(0.0)
            .table_rule(openapp_widget::HairlineStyle::new());
        let frozen =
            RichDocPdfSnapshot::prepare(&model, style, &EmbedRendererRegistry::new(), None)
                .unwrap();
        assert!(frozen.pages().len() > 2);
        let pages = frozen.pages().len();
        assert!(frozen
            .pages()
            .iter()
            .any(|page| page.notes().iter().any(|note| note.source() == source)));
        model.remove_note(&source).unwrap();
        drop(model);
        let bytes = frozen
            .to_bytes(
                &openapp_paint::pdf::PdfMetadata::default()
                    .with_title("G259 original native notes"),
                Default::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        assert!(bytes.len() > 1000);
        assert!(String::from_utf8_lossy(&bytes).contains("/Dest"));
        if let Some(root) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            let root = std::path::PathBuf::from(root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("g259-native-notes.pdf"), bytes).unwrap();
            std::fs::write(root.join("g259-native-notes-pages.txt"), pages.to_string()).unwrap();
        }
        for page in 0..pages {
            let (_, painted) = crate::rich_doc_area::content::render_snapshot_for_test(
                frozen.content.clone(),
                page,
                Rect::new(0.0, 0.0, 340.0, 220.0),
                &format!("g259-detached-note-page-{page}"),
            );
            assert!(painted);
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=optional frozen number glyphs share the preview/PDF page replay and original native counters
#[test]
fn g139_frozen_page_numbers_keep_original_range_labels_and_replay_after_owner_drop() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::{Sizable, WidgetApp};
        let (plain, decorated) = {
            let mut model = RichDocModel::new();
            assert!(model.set_page_setup(
                PageSetup::default()
                    .with_page_width(240.)
                    .with_page_height(180.)
                    .with_margin_left(20.)
                    .with_margin_right(20.)
                    .with_margin_top(30.)
                    .with_margin_bottom(20.),
            ));
            for page in 0..3 {
                if page > 0 {
                    model.push_page_break();
                }
                model.push_paragraph("Frozen native page", RichStyle::plain());
            }
            let before = model.version();
            let plain = RichDocPdfSnapshot::prepare_range(
                &model,
                style(Direction::Ltr),
                &EmbedRendererRegistry::new(),
                None,
                1..3,
            )
            .unwrap();
            let numbered_style = style(Direction::Ltr).with_page_numbers(
                TextStyle::plain(12., Color::rgb(20, 160, 40)),
                openapp_geo::Point::new(12., 8.),
            );
            let decorated = RichDocPdfSnapshot::prepare_range(
                &model,
                numbered_style,
                &EmbedRendererRegistry::new(),
                None,
                1..3,
            )
            .unwrap();
            assert_eq!(model.version(), before);
            assert_eq!(plain.pages().len(), decorated.pages().len());
            assert_eq!(decorated.content.page_labels.len(), 2);
            assert!(matches!(
                RichDocPdfSnapshot::prepare(
                    &model,
                    style(Direction::Ltr).with_page_numbers(
                        TextStyle::plain(12., Color::rgb(0, 0, 0)),
                        openapp_geo::Point::new(f32::NAN, 0.)
                    ),
                    &EmbedRendererRegistry::new(),
                    None
                ),
                Err(RichDocPdfError::InvalidPageNumbers)
            ));
            (plain, decorated)
        };
        for snapshot in [&plain, &decorated] {
            for page in 0..2 {
                let frozen = snapshot.clone();
                let app = WidgetApp::new_once(move || {
                    WidgetApp::root(frozen.page_content(page).width(240.).height(180.))
                });
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 240.,
                    height: 180.,
                })
                .unpainted()
                .install(app);
                for _ in 0..4 {
                    h.tick();
                }
                let mut green = 0;
                for y in 6..30 {
                    for x in 190..230 {
                        let p = h.pixel_at(x, y);
                        if p[1] > 90 && p[0] < 70 && p[2] < 100 {
                            green += 1;
                        }
                    }
                }
                if !snapshot.content.page_labels.is_empty() {
                    assert!(
                        green > 5,
                        "frozen page {page} has {green} decoration pixels"
                    );
                } else {
                    assert_eq!(green, 0);
                }
            }
        }
        let bytes = decorated
            .clone()
            .with_points_per_unit(0.75)
            .unwrap()
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        output("g139-frozen-page-numbers.pdf", &bytes);
    });
}
