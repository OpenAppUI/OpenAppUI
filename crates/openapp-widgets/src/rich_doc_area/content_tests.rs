//! Actual detached raster witnesses for immutable prepared content.
// Keep detached witnesses inside an explicit test module for source audits.
#[cfg(test)]
pub(super) mod tests {
    use super::super::*;
    use openapp_platform::{headless::HeadlessHarness, WindowId};
    use openapp_style::Theme;
    use openapp_text::{DocObjectRenderer, ObjectMeasureCtx, RichStyle, StyledParagraphCell};
    use openapp_widget::WidgetApp;
    use std::any::Any;
    const GREEN: Color = Color::rgb(21, 167, 73);
    const RED: Color = Color::rgb(241, 10, 20);
    const PURPLE: Color = Color::rgb(170, 31, 223);
    const CYAN: Color = Color::rgb(3, 202, 240);
    struct Embed {
        color: Color,
        calls: Rc<Cell<usize>>,
    }
    impl DocEmbedRenderer for Embed {
        fn measure(&self, _: &dyn Any, _: f32) -> f32 {
            26.0
        }
        fn paint(
            &self,
            _: &dyn Any,
            ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            bounds: Rect<Local>,
        ) {
            self.calls.set(self.calls.get() + 1);
            ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
        }
    }
    struct Object(Rc<RefCell<Vec<u64>>>);
    impl DocObjectRenderer for Object {
        fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
            Size {
                width: 25.0,
                height: 18.0,
            }
        }
        fn paint(
            &self,
            payload: &dyn Any,
            ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            bounds: Rect<Local>,
        ) {
            self.0
                .borrow_mut()
                .push(*payload.downcast_ref::<u64>().unwrap());
            ctx.painter.fill_rect(bounds, &Paint::Solid(PURPLE));
        }
    }
    struct DirectContent {
        entry: BlockLayout,
        resources: ContentResources,
        renderers: ContentRenderers,
        theme: openapp_style::RichDocAreaTheme,
    }
    enum Program {
        Snapshot(Rc<DocContentSnapshot>, usize, Rect<Committed>),
        Direct(Rc<DirectContent>),
    }
    struct Canvas {
        sizing: openapp_widget::LayoutStyle,
        program: Program,
        result: Rc<Cell<bool>>,
    }
    impl Renderable for Canvas {
        fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
            ctx.painter
                .fill_rect(bounds, &Paint::Solid(Color::rgb(255, 255, 255)));
            let result = match &self.program {
                Program::Snapshot(snapshot, page, dst) => snapshot.paint_page(ctx, *page, *dst),
                Program::Direct(data) => {
                    let inputs = ContentPaintInputs {
                        theme: &data.theme,
                        parts: None,
                        renderers: &data.renderers,
                        resources: &data.resources,
                        selection: None,
                        selected_block: None,
                        outline: None,
                        in_cell_edit: None,
                        cell_preedit: None,
                        cell_selection: None,
                        find_cell_band: None,
                        direction: openapp_geo::LayoutDirection::Ltr,
                        fields: None,
                        physical_page: None,
                        region_role: None,
                        field_column: None,
                        preedit_map: None,
                    };
                    paint_fragment_content(
                        ctx,
                        FragmentPaint {
                            frame: ContentFrame {
                                entry: &data.entry,
                                source: ContentSource::Body(0),
                                origin: Point::new(33.0 + data.entry.indent, 37.0),
                                width: 125.0,
                                height: data.entry.height,
                                show_break_markers: false,
                            },
                            clip: None,
                            table_slice: None,
                            first_fragment: true,
                            native_lines: None,
                            marker_x: 33.0,
                            preedit: None,
                            paragraph_selection: None,
                            find_band: None,
                            squiggles: &[],
                            block_flat_start: 0,
                            spelling_color: None,
                            paint_objects: true,
                        },
                        &inputs,
                    );
                    true
                }
            };
            self.result.set(result);
            ctx.painter
                .fill_rect(Rect::new(322.0, 220.0, 8.0, 8.0), &Paint::Solid(CYAN));
        }
    }
    impl openapp_widget::Sizable for Canvas {
        fn sizing(&self) -> &openapp_widget::LayoutStyle {
            &self.sizing
        }
        fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
            &mut self.sizing
        }
    }
    impl Widget for Canvas {
        fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
            Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&openapp_style::StyleProps> {
            None
        }
        fn layout_style(&self) -> openapp_widget::LayoutStyle {
            openapp_widget::Sizable::into_layout_style(self)
        }
    }
    fn destination() -> Rect<Committed> {
        Rect::new(13.0, 17.0, 300.0, 190.0)
    }
    fn render(program: Program, caption: &str) -> (Vec<u8>, bool) {
        let result = Rc::new(Cell::new(false));
        let canvas = Canvas {
            sizing: Default::default(),
            program,
            result: result.clone(),
        };
        let app = WidgetApp::new_once(move || WidgetApp::root(canvas))
            .theme(openapp_signals::Signal::new(Theme::light()));
        let mut h: HeadlessHarness<WidgetApp> = openapp_widgets_testkit::MountSpec::new(Size {
            width: 340.0,
            height: 250.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(h.window_id(), WindowId::MAIN);
        let frame = h.framebuffer_rgba().to_vec();
        let p = ((224 * 340 + 326) * 4) as usize;
        assert_eq!(
            &frame[p..p + 4],
            &[3, 202, 240, 255],
            "content replay restores its transform and clip before the outside landmark"
        );
        if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &std::path::PathBuf::from(output).join(caption),
                None,
            )
            .unwrap();
        }
        (frame, result.get())
    }

    /// Reuse the existing detached native raster/clip-landmark harness from private
    /// fragment controls without creating another canvas or document paint owner.
    pub(in crate::rich_doc_area) fn render_snapshot_for_test(
        snapshot: Rc<DocContentSnapshot>,
        page: usize,
        dst: Rect<Committed>,
        caption: &str,
    ) -> (Vec<u8>, bool) {
        render(Program::Snapshot(snapshot, page, dst), caption)
    }

    fn count(frame: &[u8], rgba: [u8; 4]) -> usize {
        frame.chunks_exact(4).filter(|pixel| *pixel == rgba).count()
    }
    fn setup() -> PageSetup {
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(190.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(2)
            .with_column_gap(10.0)
    }
    fn prepare(
        model: &RichDocModel,
        registry: &EmbedRendererRegistry,
        object: Option<&dyn DocObjectRenderer>,
    ) -> (DocLayoutIndex, DocPageLayout) {
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        index
            .prepare_pages(
                model,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                model.page_setup(),
                registry.seam(),
                object,
            )
            .unwrap();
        (index, pages)
    }
    #[test]
    fn snapshot_outlives_model_layout_and_registration_owners_with_identical_native_content() {
        openapp_widgets_testkit::on_main(|| {
            let mut model = RichDocModel::new();
            assert!(model.set_page_setup(setup()));
            model.push_paragraph("frozen title", RichStyle::plain());
            model.push_paragraph("bullet body", RichStyle::plain());
            model.toggle_list(
                DocCaret {
                    block: 1,
                    pos: BytePos(0),
                },
                DocCaret {
                    block: 1,
                    pos: BytePos(0),
                },
                openapp_text::ListStyle::Bullet,
            );
            model.push_rule();
            model.push_embed(Rc::new(7u64));
            model.push_paragraph("inline slot", RichStyle::plain());
            let _ = model.insert_object(
                DocCaret {
                    block: 4,
                    pos: BytePos(0),
                },
                Rc::new(17u64),
            );
            model.push_table(2, 2);
            assert!(model.set_table_cell(
                5,
                CellAddr::new(0, 0),
                StyledParagraphCell::with_text("cell alpha", RichStyle::plain())
            ));
            assert!(model.set_table_cell(
                5,
                CellAddr::new(1, 1),
                StyledParagraphCell::with_text("cell beta", RichStyle::plain())
            ));
            model.push_paragraph(&"continued word ".repeat(130), RichStyle::plain());
            let calls = Rc::new(Cell::new(0));
            let object_calls = Rc::new(RefCell::new(Vec::new()));
            let object: Rc<dyn DocObjectRenderer> = Rc::new(Object(object_calls.clone()));
            let mut registry = EmbedRendererRegistry::new();
            registry.set_fallback(Embed {
                color: GREEN,
                calls: calls.clone(),
            });
            let (mut index, mut pages) = prepare(&model, &registry, Some(object.as_ref()));
            assert!(pages.pages().len() >= 2);
            assert!(pages
                .pages()
                .iter()
                .flat_map(|page| &page.slices)
                .any(|slice| slice.first_line > 0));
            let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
            let snapshot = Rc::new(
                DocContentSnapshot::from_prepared(
                    &model,
                    &index,
                    &pages,
                    0..pages.pages().len(),
                    None,
                    &theme,
                    &registry,
                    Some(object.clone()),
                )
                .expect("valid native fixture page preparation"),
            );
            assert_eq!(snapshot.pages.len(), pages.pages().len());
            let (before, valid) = render(
                Program::Snapshot(snapshot.clone(), 0, destination()),
                "snapshot-owned-before",
            );
            assert!(valid);
            assert!(
                count(&before, [21, 167, 73, 255]) > 30,
                "actual embed slot uses the frozen renderer"
            );
            assert!(
                count(&before, [170, 31, 223, 255]) > 30,
                "actual inline object callback paints"
            );
            assert!(calls.get() > 0 && !object_calls.borrow().is_empty());
            assert!(object_calls.borrow().iter().all(|&payload| payload == 17));
            model = RichDocModel::new();
            assert!(model.set_page_setup(setup()));
            model.push_paragraph("replacement", RichStyle::plain());
            registry.set_fallback(Embed {
                color: RED,
                calls: calls.clone(),
            });
            index
                .prepare_pages(
                    &model,
                    &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                    &mut pages,
                    setup(),
                    None,
                    None,
                )
                .unwrap();
            assert_eq!(pages.pages().len(), 1);
            drop(model);
            drop(index);
            drop(pages);
            drop(registry);
            drop(object);
            calls.set(0);
            object_calls.borrow_mut().clear();
            let (after, valid) = render(
                Program::Snapshot(snapshot, 0, destination()),
                "snapshot-owned-after-drop",
            );
            assert!(valid);
            assert!(
            before == after,
            "framework content, cells, pagination and registration slots stay frozen after all original owners are destroyed"
        );
            assert_eq!(count(&after, [241, 10, 20, 255]), 0);
            assert!(calls.get() > 0 && !object_calls.borrow().is_empty());
            assert!(object_calls.borrow().iter().all(|&payload| payload == 17));
        });
    }
    #[test]
    fn requested_page_freezes_only_referenced_blocks_and_invalid_replays_paint_nothing() {
        openapp_widgets_testkit::on_main(|| {
            let mut model = RichDocModel::new();
            assert!(model.set_page_setup(setup()));
            for n in 0..40 {
                model.push_paragraph(&format!("row {n}"), RichStyle::plain());
            }
            let registry = EmbedRendererRegistry::new();
            let (index, pages) = prepare(&model, &registry, None);
            assert!(pages.pages().len() >= 3);
            let snapshot = Rc::new(
                DocContentSnapshot::from_prepared(
                    &model,
                    &index,
                    &pages,
                    1..2,
                    None,
                    &openapp_style::defaults::rich_doc_area(&Theme::light()),
                    &registry,
                    None,
                )
                .expect("valid native fixture page preparation"),
            );
            assert_eq!(snapshot.pages.len(), 1);
            assert!(snapshot.entries.len() < index.entries().len());
            let expected: std::collections::HashSet<_> = pages.pages()[1]
                .slices
                .iter()
                .map(|slice| slice.block)
                .collect();
            assert_eq!(
                snapshot
                    .entries
                    .iter()
                    .map(|entry| entry.layout.id)
                    .collect::<std::collections::HashSet<_>>(),
                expected
            );
            drop(model);
            drop(index);
            drop(pages);
            drop(registry);
            let (valid, painted) = render(
                Program::Snapshot(snapshot.clone(), 0, destination()),
                "snapshot-page-selected",
            );
            assert!(painted);
            let (invalid, painted) = render(
                Program::Snapshot(snapshot.clone(), 1, destination()),
                "snapshot-page-invalid",
            );
            assert!(!painted);
            assert!(valid != invalid);
            let (empty, painted) = render(
                Program::Snapshot(snapshot, 0, Rect::new(13.0, 17.0, 0.0, 190.0)),
                "snapshot-destination-empty",
            );
            assert!(!painted);
            assert_eq!(invalid, empty);
        });
    }
    #[test]
    fn native_shared_fragment_draws_the_prepared_list_marker_without_a_snapshot_owner() {
        openapp_widgets_testkit::on_main(|| {
            let mut model = RichDocModel::new();
            model.push_paragraph("marker body", RichStyle::plain());
            model.toggle_list(
                DocCaret::start(),
                DocCaret::start(),
                openapp_text::ListStyle::Bullet,
            );
            let registry = EmbedRendererRegistry::new();
            let (index, _) = prepare(&model, &registry, None);
            let entry = index.entries()[0].clone();
            assert!(entry.marker.is_some() && entry.indent >= openapp_text::LIST_INDENT);
            let data = Rc::new(DirectContent {
                resources: ContentResources::from_model(&model, 0, &entry),
                entry,
                renderers: ContentRenderers::new(registry, None),
                theme: openapp_style::defaults::rich_doc_area(&Theme::light()),
            });
            drop(model);
            drop(index);
            let (frame, painted) = render(Program::Direct(data), "snapshot-direct-common-marker");
            assert!(painted);
            let ink = (37..56)
                .flat_map(|y| (33..54).map(move |x| (y * 340 + x) * 4))
                .filter(|&i| frame[i] < 128 && frame[i + 1] < 128 && frame[i + 2] < 128)
                .count();
            assert!(
            ink > 0,
            "the shared fragment body must paint actual native marker glyphs in their independently placed gutter"
        );
        });
    }

    #[test]
    fn f4a1_frozen_body_and_cell_glyphs_preserve_actual_insets_after_owner_retirement() {
        openapp_widgets_testkit::on_main(|| {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let body_color = Color::rgb(17, 77, 213);
            let cell_color = Color::rgb(190, 33, 155);
            let mut model = RichDocModel::new();
            let page = setup().with_column_count(1);
            assert!(model.set_page_setup(page));
            model.push_paragraph("MMMM", RichStyle::plain().with_color(Some(body_color)));
            model.insert_table_block(
                DocCaret {
                    block: 0,
                    pos: BytePos(4),
                },
                1,
                1,
            );
            let mut cell = StyledParagraphCell::with_text(
                "MMMM",
                RichStyle::plain().with_color(Some(cell_color)),
            );
            assert!(model.set_table_cell(1, openapp_model::CellAddr::new(0, 0), cell.clone()));
            let registry = EmbedRendererRegistry::new();
            let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
            let snapshot = |model: &RichDocModel| {
                let (index, pages) = prepare(model, &registry, None);
                assert_eq!(pages.pages().len(), 1);
                Rc::new(
                    DocContentSnapshot::from_prepared(
                        model,
                        &index,
                        &pages,
                        0..1,
                        None,
                        &theme,
                        &registry,
                        None,
                    )
                    .expect("valid native fixture page preparation"),
                )
            };
            let zero = snapshot(&model);
            let (before, valid) = render(
                Program::Snapshot(zero, 0, destination()),
                "f4a1-snapshot-zero",
            );
            assert!(valid);
            let indents = openapp_text::ParagraphIndents::default()
                .with_left(24.0)
                .with_right(36.0)
                .with_first_line(0.0);
            model.set_paragraph_props(
                0,
                openapp_text::ParagraphProps::default().with_indents(indents),
            );
            cell.paras[0].props.indents = indents;
            assert!(model.set_table_cell(1, openapp_model::CellAddr::new(0, 0), cell));
            let frozen = snapshot(&model);
            let (after, valid) = render(
                Program::Snapshot(frozen.clone(), 0, destination()),
                "f4a1-snapshot-insets",
            );
            assert!(valid);
            let leftmost = |pixels: &[u8], rgb: [u8; 3]| {
                pixels
                    .chunks_exact(4)
                    .enumerate()
                    .filter(|(_, pixel)| pixel[..3] == rgb && pixel[3] == 255)
                    .map(|(i, _)| i % 340)
                    .min()
                    .expect("actual colored native glyph interiors")
            };
            for rgb in [[17, 77, 213], [190, 33, 155]] {
                assert_eq!(
                    leftmost(&after, rgb) - leftmost(&before, rgb),
                    24,
                    "snapshot body/cell native glyphs consume their prepared inset once"
                );
            }
            drop(model);
            drop(registry);
            let (retired, valid) = render(
                Program::Snapshot(frozen, 0, destination()),
                "f4a1-snapshot-retired",
            );
            assert!(valid);
            assert_eq!(
                retired, after,
                "snapshot paints identical content after source owners retire"
            );
        });
    }

    #[test]
    fn f9a_frozen_pages_paint_only_their_original_assigned_row_ink() {
        openapp_widgets_testkit::on_main(|| {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let colors = [[198, 11, 38], [17, 155, 63], [21, 57, 211], [190, 33, 155]];
            let mut model = RichDocModel::new();
            model.push_table(4, 1);
            assert!(model.set_page_setup(
                (PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(300.0)
                    .with_page_height(110.0)
                    .with_margin_top(20.0)
                    .with_margin_bottom(20.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0)
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            for (row, rgb) in colors.iter().enumerate() {
                assert!(model.resize_row(0, row as u32, 40.0));
                assert!(model.set_table_cell(
                    0,
                    openapp_model::CellAddr::new(row as u32, 0),
                    StyledParagraphCell::with_text(
                        format!("ROW{row}"),
                        RichStyle::plain().with_color(Some(Color::rgb(rgb[0], rgb[1], rgb[2])))
                    )
                ));
            }
            let registry = EmbedRendererRegistry::new();
            let (index, pages) = prepare(&model, &registry, None);
            assert_eq!(pages.pages().len(), 4);
            let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
            let snapshot = Rc::new(
                DocContentSnapshot::from_prepared(
                    &model,
                    &index,
                    &pages,
                    0..4,
                    None,
                    &theme,
                    &registry,
                    None,
                )
                .expect("valid native fixture page preparation"),
            );
            drop(model);
            drop(index);
            drop(pages);
            drop(registry);
            for page in 0..4 {
                let (frame, painted) = render(
                    Program::Snapshot(snapshot.clone(), page, Rect::new(13.0, 17.0, 300.0, 110.0)),
                    &format!("f9a-snapshot-row-{page}"),
                );
                assert!(painted);
                for (row, rgb) in colors.iter().enumerate() {
                    let ink = frame
                        .chunks_exact(4)
                        .filter(|pixel| pixel[..3] == *rgb && pixel[3] == 255)
                        .count();
                    if row == page {
                        assert!(
                            ink > 20,
                            "page{page} must paint real native glyphs of original row{row}"
                        );
                    } else {
                        assert_eq!(ink, 0, "page{page} cannot duplicate native ink from unassigned original row{row}");
                    }
                }
            }
        });
    }

    #[test]
    fn f4a1_common_cell_marker_honors_prepared_signed_offset_without_model_commands() {
        openapp_widgets_testkit::on_main(|| {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let mut model = RichDocModel::new();
            model.push_table(1, 1);
            let mut cell = StyledParagraphCell::with_text(
                "M",
                RichStyle::plain().with_color(Some(Color::rgb(20, 60, 200))),
            );
            cell.paras[0].props.list = openapp_text::ListStyle::Bullet;
            assert!(model.set_table_cell(0, openapp_model::CellAddr::new(0, 0), cell));
            let registry = EmbedRendererRegistry::new();
            let (index, _) = prepare(&model, &registry, None);
            let entry = index.entries()[0].clone();
            let mut shifted = entry.clone();
            let BlockLayoutKind::Table(rows) = &mut shifted.kind else {
                unreachable!()
            };
            assert_eq!(rows[0].cells[0].paras[0].indent, 28.0);
            rows[0].cells[0].paras[0].indent = 22.0;
            // Independent prepared input isolates common paint from normalization,
            // commands, history and the horizontal layout producer in the joint cut.
            let data = |entry: BlockLayout| {
                Rc::new(DirectContent {
                    resources: ContentResources::from_model(&model, 0, &entry),
                    entry,
                    renderers: ContentRenderers::new(EmbedRendererRegistry::new(), None),
                    theme: openapp_style::defaults::rich_doc_area(&Theme::light()),
                })
            };
            let (before, valid) = render(Program::Direct(data(entry)), "f4a1-prepared-marker-zero");
            assert!(valid);
            let (after, valid) = render(
                Program::Direct(data(shifted)),
                "f4a1-prepared-marker-negative",
            );
            assert!(valid);
            let leftmost = |pixels: &[u8]| {
                (30..90)
                    .flat_map(|y| (0..100).map(move |x| (x, (y * 340 + x) * 4)))
                    .filter(|(_, i)| pixels[*i] < 96 && pixels[*i + 1] < 96 && pixels[*i + 2] < 96)
                    .map(|(x, _)| x)
                    .min()
                    .expect("real native black marker, distinct from blue cell text and gray grid")
            };
            assert_eq!(leftmost(&before) as isize - leftmost(&after) as isize, 6,
            "shared cell marker paint must preserve the six-pixel prepared displacement independently of model commands");
        });
    }

    #[test]
    fn f9a_explicit_original_row_receipt_paints_its_ink_without_recarving() {
        openapp_widgets_testkit::on_main(|| {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let colors = [[198, 11, 38], [17, 155, 63], [21, 57, 211]];
            let setup = (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(300.0)
                .with_page_height(110.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_column_count(1)
                .with_column_gap(0.0);
            let registry = EmbedRendererRegistry::new();
            let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
            let mut snapshots = Vec::new();
            // Actual three-row source versus an independent one-row reference.
            // Both consumers receive ONE legal row receipt, without trusting carve.
            for count in [3, 1] {
                let mut model = RichDocModel::new();
                let table = model.push_table(count, 1);
                assert!(model.set_page_setup(setup.clone()));
                for row in 0..count {
                    let original = if count == 1 { 1 } else { row as usize };
                    let rgb = colors[original];
                    assert!(model.resize_row(0, row, 40.0));
                    assert!(model.set_table_cell(
                        0,
                        openapp_model::CellAddr::new(row, 0),
                        StyledParagraphCell::with_text(
                            format!("ROW{original}"),
                            RichStyle::plain().with_color(Some(Color::rgb(rgb[0], rgb[1], rgb[2])))
                        )
                    ));
                }
                let (index, pages) = prepare(&model, &registry, None);
                let mut snapshot = DocContentSnapshot::from_prepared(
                    &model,
                    &index,
                    &pages,
                    0..1,
                    None,
                    &theme,
                    &registry,
                    None,
                )
                .expect("valid native fixture page preparation");
                assert!(
                    snapshot
                        .entries
                        .iter()
                        .any(|entry| entry.layout.id == table),
                    "original prepared table/resources exist independently of carving"
                );
                let row = usize::from(count == 3);
                snapshot.pages[0].slices = vec![openapp_text::BlockSlice::new(table)
                    .with_table_rows(Some(row..row + 1))
                    .with_height(
                        40.0 + 2.0 * openapp_text::DocLayoutIndex::new().table_rule_width(),
                    )];
                snapshots.push(Rc::new(snapshot));
                // Model, index and page engine retire here; only prepared resources remain.
            }
            drop(registry);
            let draw = |snapshot, caption| {
                let result = Rc::new(Cell::new(false));
                let canvas = Canvas {
                    sizing: Default::default(),
                    result: result.clone(),
                    program: Program::Snapshot(snapshot, 0, Rect::new(13.0, 17.0, 300.0, 110.0)),
                };
                let app = WidgetApp::new_once(move || WidgetApp::root(canvas))
                    .theme(openapp_signals::Signal::new(Theme::light()));
                let mut h: HeadlessHarness<WidgetApp> =
                    openapp_widgets_testkit::MountSpec::new(Size {
                        width: 340.0,
                        height: 250.0,
                    })
                    .unpainted()
                    .install(app);
                let mut ops = 0;
                for _ in 0..3 {
                    h.tick();
                    ops = ops.max(
                        h.last_frame()
                            .expect("actual native frame report")
                            .paint_ops,
                    );
                }
                assert!(
                    result.get() && ops > 0,
                    "a real page paint, not an idle skip"
                );
                let frame = h.framebuffer_rgba();
                openapp_widgets_testkit::dump(&mut h, caption).unwrap();
                (frame, ops)
            };
            let (actual, actual_ops) =
                draw(snapshots.remove(0), "f9a-snapshot-explicit-original-row1");
            let (reference, reference_ops) =
                draw(snapshots.remove(0), "f9a-snapshot-one-row-reference");
            let ink = |pixels: &[u8], rgb: [u8; 3]| {
                pixels
                    .chunks_exact(4)
                    .filter(|pixel| pixel[..3] == rgb && pixel[3] == 255)
                    .count()
            };
            let counts = colors.map(|rgb| ink(&actual, rgb));
            let reference_ink = ink(&reference, colors[1]);
            assert!(
                reference_ink > 20,
                "the independent native glyph reference is real"
            );
            eprintln!("F9A_EXPLICIT_ROW_METRICS ink={counts:?} reference_green={reference_ink} drawops={actual_ops} reference_drawops={reference_ops}");
            // Evaluate every oracle before asserting: the combined cut cannot hide
            // extra clipped row visits behind an earlier source-offset failure.
            assert!(counts[1] > 20 && counts[0] == 0 && counts[2] == 0 && actual_ops == reference_ops,
            "explicit original row1 receipt: RGB ink={counts:?}, reference green={reference_ink}; actual drawops={actual_ops}, one-row reference={reference_ops}; only assigned row ink and work are allowed independently of carving");
        });
    }

    #[test]
    fn f4a1_frozen_signed_left_retains_glyph_ink_in_the_paper_gutter() {
        openapp_widgets_testkit::on_main(|| {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let (zero, negative) = {
                let mut model = RichDocModel::new();
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(220.0)
                        .with_page_height(160.0)
                        .with_margin_top(24.0)
                        .with_margin_right(32.0)
                        .with_margin_bottom(24.0)
                        .with_margin_left(32.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                model.push_paragraph("M", {
                    let mut sync_fixture = RichStyle::plain();
                    sync_fixture.color = Some(Color::rgb(20, 60, 200));
                    sync_fixture
                });
                let registry = EmbedRendererRegistry::new();
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                let capture = |model: &RichDocModel| {
                    let (index, pages) = prepare(model, &registry, None);
                    assert_eq!(pages.pages().len(), 1);
                    Rc::new(
                        DocContentSnapshot::from_prepared(
                            model,
                            &index,
                            &pages,
                            0..1,
                            None,
                            &theme,
                            &registry,
                            None,
                        )
                        .expect("valid native fixture page preparation"),
                    )
                };
                let zero = capture(&model);
                model.set_paragraph_props(
                    0,
                    openapp_text::ParagraphProps::default()
                        .with_indents(openapp_text::ParagraphIndents::default().with_left(-6.0)),
                );
                let negative = capture(&model);
                (zero, negative)
            };
            let dst = Rect::new(13.0, 17.0, 220.0, 160.0);
            let (before, valid) =
                render(Program::Snapshot(zero, 0, dst), "f4a1-signed-snapshot-zero");
            assert!(valid);
            let (after, valid) = render(
                Program::Snapshot(negative, 0, dst),
                "f4a1-signed-snapshot-negative",
            );
            assert!(valid);
            let ink = |pixels: &[u8]| -> std::collections::BTreeSet<(usize, usize)> {
                pixels
                    .chunks_exact(4)
                    .enumerate()
                    .filter(|(_, p)| p[0] < 60 && p[1] < 100 && p[2] > 130 && p[3] == 255)
                    .map(|(i, _)| (i % 340, i / 340))
                    .collect()
            };
            let before = ink(&before);
            assert!(before.len() > 4, "real native frozen glyph zero control");
            let after = ink(&after);
            let expected = before
                .iter()
                .map(|&(x, y)| (x - 6, y))
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(after,expected,"frozen signed ink must remain complete in the paper gutter after source owners retire");
        });
    }

    #[test]
    fn f4a1_frozen_signed_right_reveals_glyph_ink_after_source_retirement() {
        openapp_widgets_testkit::on_main(|| {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let setup = (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(220.0)
                .with_page_height(160.0)
                .with_margin_top(24.0)
                .with_margin_right(32.0)
                .with_margin_bottom(24.0)
                .with_margin_left(32.0)
                .with_column_count(1)
                .with_column_gap(0.0);
            let (zero, negative) = {
                let mut model = RichDocModel::new();
                assert!(model.set_page_setup(setup.clone()));
                let text = "MMMMMMMMMM";
                model.push_paragraph(
                    text,
                    RichStyle::plain().with_color(Some(Color::rgb(17, 77, 213))),
                );
                model.set_paragraph_props(
                    0,
                    openapp_text::ParagraphProps::default().with_font_size(Some(20.0)),
                );
                let registry = EmbedRendererRegistry::new();
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                let capture = |model: &RichDocModel| {
                    let (index, pages) = prepare(model, &registry, None);
                    assert_eq!(pages.pages().len(), 1);
                    let eof = index.entries()[0]
                        .shaped()
                        .unwrap()
                        .caret_rect(BytePos(text.len()))
                        .origin
                        .x;
                    let width = setup.column_width();
                    assert!(eof>width+1.0&&eof<width+28.0,"native frozen unbreakable word must occupy the available right gutter: {eof}, {width}");
                    Rc::new(
                        DocContentSnapshot::from_prepared(
                            model,
                            &index,
                            &pages,
                            0..1,
                            None,
                            &theme,
                            &registry,
                            None,
                        )
                        .expect("valid native fixture page preparation"),
                    )
                };
                let zero = capture(&model);
                model.set_paragraph_props(
                    0,
                    openapp_text::ParagraphProps::default()
                        .with_font_size(Some(20.0))
                        .with_indents(openapp_text::ParagraphIndents::default().with_right(-28.0)),
                );
                let negative = capture(&model);
                (zero, negative)
            };
            let dst = Rect::new(13.0, 17.0, 220.0, 160.0);
            let edge =
                (dst.origin.x + setup.column_rect(0).unwrap().origin.x + setup.column_width())
                    .ceil() as usize;
            let (before, valid) = render(
                Program::Snapshot(zero, 0, dst),
                "f4a1-signed-snapshot-right-zero",
            );
            assert!(valid);
            let (after, valid) = render(
                Program::Snapshot(negative, 0, dst),
                "f4a1-signed-snapshot-right-negative",
            );
            assert!(valid);
            let outside = |pixels: &[u8]| {
                pixels
                    .chunks_exact(4)
                    .enumerate()
                    .filter(|(i, p)| {
                        i % 340 >= edge && i % 340 < edge + 28 && p[..] == [17, 77, 213, 255]
                    })
                    .count()
            };
            let before = outside(&before);
            let after = outside(&after);
            assert_eq!(before, 0, "zero-inset frozen column clip is the control");
            assert!(after>4,"frozen negative right must reveal native glyph ink after source retirement; zero={before}, negative={after}");
        });
    }

    fn f9f_frozen_cell_object_row(page: usize) {
        openapp_widgets_testkit::on_main(move || {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let records = Rc::new(RefCell::new(Vec::new()));
            let snapshot = {
                let mut model = RichDocModel::new();
                model.push_table(2, 2);
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(300.0)
                        .with_page_height(120.0)
                        .with_margin_top(20.0)
                        .with_margin_right(20.0)
                        .with_margin_bottom(20.0)
                        .with_margin_left(20.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                for row in 0..2 {
                    assert!(model.resize_row(0, row, 44.0));
                    let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
                    cell.paras[0].props.font_size = Some(26.0);
                    cell.paras[0]
                        .text
                        .insert_object(BytePos(0), Rc::new((row as u64 + 1) * 10));
                    assert!(model.set_table_cell(0, openapp_model::CellAddr::new(row, row), cell));
                    assert!(model.set_table_cell(
                        0,
                        openapp_model::CellAddr::new(row, 1 - row),
                        StyledParagraphCell::with_text(
                            "M",
                            RichStyle::plain()
                                .with_bold(true)
                                .with_color(Some(Color::rgb(17, 77, 213)))
                        )
                    ));
                }
                let registry = EmbedRendererRegistry::new();
                let renderer: Rc<dyn DocObjectRenderer> = Rc::new(Object(records.clone()));
                let (index, pages) = prepare(&model, &registry, Some(renderer.as_ref()));
                assert_eq!(
                    pages.pages().len(),
                    2,
                    "real original rows must occupy two native pages"
                );
                let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
                    panic!("actual prepared table required")
                };
                for (row, layout) in rows.iter().enumerate() {
                    let paragraph = &layout.cells[row].paras[0];
                    assert_eq!(
                        paragraph.object_ids.len(),
                        1,
                        "checked native shape preserves original cell ID"
                    );
                    assert_eq!(
                        paragraph.shaped.placeholder_rects()[0].size,
                        Size {
                            width: 25.0,
                            height: 18.0
                        },
                        "real typed renderer measured the original cell placeholder"
                    );
                }
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                Rc::new(
                    DocContentSnapshot::from_prepared(
                        &model,
                        &index,
                        &pages,
                        page..page + 1,
                        None,
                        &theme,
                        &registry,
                        Some(renderer),
                    )
                    .expect("valid native fixture page preparation"),
                )
            };
            let mut diagnostic = format!(
                "selected_page={page} assigned_original_ranges={:?}\n",
                snapshot.pages[0]
                    .slices
                    .iter()
                    .map(|slice| slice.table_rows.clone())
                    .collect::<Vec<_>>()
            );
            for block in &snapshot.entries {
                if let BlockLayoutKind::Table(rows) = &block.layout.kind {
                    diagnostic.push_str(&format!("prepared_original_rows={}\n", rows.len()));
                    for (row, prepared) in rows.iter().enumerate() {
                        for (column, cell) in prepared.cells.iter().enumerate() {
                            for (paragraph, para) in cell.paras.iter().enumerate() {
                                let retained = block.resources.cell_objects(row, column, paragraph);
                                let payloads: Vec<_> = retained
                                    .iter()
                                    .map(|object| {
                                        object
                                            .payload
                                            .as_ref()
                                            .and_then(|payload| payload.downcast_ref::<u64>())
                                            .copied()
                                    })
                                    .collect();
                                diagnostic.push_str(&format!("original_row={row} column={column} paragraph={paragraph} native_ids={:?} retained_payloads={payloads:?} native_slots={:?}\n",para.object_ids,para.shaped.placeholder_rects()));
                            }
                        }
                    }
                }
            }
            if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                let out = std::path::PathBuf::from(out);
                std::fs::create_dir_all(&out).unwrap();
                std::fs::write(
                    out.join(format!("f9f-frozen-original-cell-row-{page}-resources.txt")),
                    diagnostic,
                )
                .unwrap();
            }
            let (frame, painted) = render(
                Program::Snapshot(snapshot, 0, Rect::new(13.0, 17.0, 300.0, 120.0)),
                &format!("f9f-frozen-original-cell-row-{page}"),
            );
            assert!(painted);
            assert!(
                count(&frame, [17, 77, 213, 255]) > 4,
                "actual assigned-row native glyph control must paint after source retirement"
            );
            let expected = (page as u64 + 1) * 10;
            assert!(!records.borrow().is_empty(), "frozen cell object callback must retain its original typed payload after all source owners retire");
            assert!(
                records.borrow().iter().all(|&payload| payload == expected),
                "only assigned original row payload may paint"
            );
            assert!(
                count(&frame, [170, 31, 223, 255]) > 100,
                "actual typed cell object ink must survive immutable replay"
            );
        });
    }
    #[test]
    fn f9f_frozen_cell_object_payload_paints_only_assigned_original_row_zero() {
        f9f_frozen_cell_object_row(0);
    }
    #[test]
    fn f9f_frozen_cell_object_payload_paints_only_assigned_original_row_one() {
        f9f_frozen_cell_object_row(1);
    }
    #[test]
    fn f9f_frozen_cell_resources_retain_selected_payload_and_release_other_page_payload() {
        openapp_widgets_testkit::on_main(|| {
            let (snapshot, selected, other) = {
                let mut model = RichDocModel::new();
                model.push_table(2, 1);
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(300.0)
                        .with_page_height(120.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                let mut weak = Vec::new();
                for row in 0..2 {
                    assert!(model.resize_row(0, row, 44.0));
                    let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
                    let payload: Rc<dyn Any> = Rc::new(row as u64);
                    weak.push(Rc::downgrade(&payload));
                    cell.paras[0].text.insert_object(BytePos(0), payload);
                    assert!(model.set_table_cell(0, openapp_model::CellAddr::new(row, 0), cell));
                }
                let registry = EmbedRendererRegistry::new();
                let renderer: Rc<dyn DocObjectRenderer> =
                    Rc::new(Object(Rc::new(RefCell::new(Vec::new()))));
                let (index, pages) = prepare(&model, &registry, Some(renderer.as_ref()));
                assert_eq!(pages.pages().len(), 2);
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                let snapshot = DocContentSnapshot::from_prepared(
                    &model,
                    &index,
                    &pages,
                    0..1,
                    None,
                    &theme,
                    &registry,
                    Some(renderer),
                )
                .expect("valid native fixture page preparation");
                (snapshot, weak.remove(0), weak.remove(0))
            };
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(
                selected.upgrade().is_some(),
                "frozen cell resources must retain the selected page's original object payload"
            );
            assert!(
                other.upgrade().is_none(),
                "a one-page snapshot must release an object used only on another original row page"
            );
            drop(snapshot);
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(
                selected.upgrade().is_none(),
                "retiring the sole prepared resource releases its last payload owner"
            );
        });
    }

    struct BodyPreeditObject(Rc<Cell<usize>>);
    impl DocObjectRenderer for BodyPreeditObject {
        fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
            Size {
                width: 80.0,
                height: 64.0,
            }
        }
        fn paint(
            &self,
            _: &dyn Any,
            ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            bounds: Rect<Local>,
        ) {
            self.0.set(self.0.get() + 1);
            ctx.painter
                .fill_rect(bounds, &Paint::Solid(Color::rgb(20, 60, 200)));
        }
    }
    fn f9f_body_area<R>(
        h: &HeadlessHarness<WidgetApp>,
        handle: &RichDocAreaHandle,
        read: impl FnOnce(&RichDocArea) -> R,
    ) -> R {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        read(
            (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
                .downcast_ref()
                .unwrap(),
        )
    }
    fn f9f_body_preedit_original(paged: bool, wrapped: bool, blink: bool) {
        openapp_widgets_testkit::on_main(move || {
            use openapp_widget::Styled as _;
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            openapp_text::install_default_text_model_registry_factory();
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), " tail");
            let (_, id) = model.insert_object(DocCaret::start(), Rc::new(()));
            model.push_paragraph("following paragraph", {
                let mut sync_fixture = RichStyle::plain();
                sync_fixture.color = Some(Color::rgb(198, 11, 38));
                sync_fixture
            });
            if paged {
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(220.0)
                        .with_page_height(220.0)
                        .with_margin_top(24.0)
                        .with_margin_bottom(24.0)
                        .with_margin_left(32.0)
                        .with_margin_right(32.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
            }
            let model = openapp_text::SharedRichDocModel::new(model);
            let calls = Rc::new(Cell::new(0));
            let hover = DocHoverReporter::new();
            let area = crate::rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .paged(paged)
                .page_zoom(1.0)
                .object_renderer(BodyPreeditObject(calls.clone()))
                .with_hover_reporter(hover.clone());
            let handle = area.handle();
            let width = if paged { 320 } else { 240 };
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: width as f32,
                height: 300.0,
            })
            .unpainted()
            .install(
                WidgetApp::new_once(move || WidgetApp::root(area))
                    .theme(openapp_signals::Signal::new(Theme::light())),
            );
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            h.observe_native_fills(fills.clone());
            h.tick_until_idle();
            let before = fills
                .records()
                .iter()
                .rev()
                .find(|fill| fill.color == Color::rgb(20, 60, 200))
                .copied()
                .unwrap()
                .rect;
            assert_eq!(
                before.size,
                Size {
                    width: 80.0,
                    height: 64.0
                },
                "actual native body typed-object before control"
            );
            h.click_at(openapp_geo::Point::new(
                before.origin.x + before.size.width - 3.0,
                before.origin.y + before.size.height / 2.0,
            ));
            h.tick_until_idle();
            assert_eq!(
                handle.selection(),
                Some(
                    DocCaret::start()..DocCaret {
                        block: 0,
                        pos: BytePos(3)
                    }
                ),
                "actual body unit selection before composition"
            );
            handle.set_caret(DocCaret::start());
            h.tick_until_idle();
            let before_blue = count(&h.framebuffer_rgba(), [20, 60, 200, 255]);
            assert!(
                before_blue > 100,
                "real native blue payload pixels before preedit"
            );
            let caption = if blink {
                "continuous-wrapped-blink"
            } else if paged {
                "paged"
            } else if wrapped {
                "continuous-wrapped"
            } else {
                "continuous"
            };
            let dump = |h: &mut HeadlessHarness<WidgetApp>, suffix: &str| {
                if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                    openapp_widgets_testkit::dump::dump_with_traces(
                        h,
                        &std::path::PathBuf::from(out).join(format!("f9f-body-{caption}-{suffix}")),
                        None,
                    )
                    .unwrap();
                }
            };
            dump(&mut h, "before");
            let version = model.borrow_untracked().version();
            let source = model.borrow_untracked().full_text();
            let mut preedit = if wrapped {
                "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda ".repeat(4)
            } else {
                "abcd".into()
            };
            if blink {
                preedit.push_str("lambda lambda ");
            }
            let before_calls = calls.get();
            let first_fill = fills.records().len();
            h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                preedit: preedit.clone(),
                cursor: Some((preedit.len(), preedit.len())),
            });
            h.tick_until_idle();
            let actual = f9f_body_area(&h, &handle, |area| {
                area.preedit_paragraph_for_test()
                    .expect("actual painted cached preedit shape")
            });
            let rects = actual.placeholder_rects();
            assert_eq!(rects.len(), 1);
            if blink {
                assert!(
                    (rects[0].size.width - 80.0).abs() < 0.01
                        && (rects[0].size.height - 64.0).abs() < 0.01,
                    "native placeholder full box allows only f32 edge-subtraction precision: {:?}",
                    rects[0]
                );
            } else {
                assert_eq!(
                    rects[0].size,
                    Size {
                        width: 80.0,
                        height: 64.0
                    }
                );
            }
            let projected = f9f_body_area(&h, &handle, |area| {
                area.projected_text_rects_for_test(0, &rects)
            });
            assert_eq!(projected.len(), 1);
            if paged {
                assert_eq!(
                    actual.line_count(),
                    1,
                    "first-line entry affine is valid for this fitting paged original"
                );
            }
            let expected = f9f_body_area(&h, &handle, |area| {
                area.projected_entry_rect_for_test(0, rects[0]).unwrap().0
            });
            if blink {
                assert!(
                    (expected.size.width - 80.0).abs() < 0.01
                        && (expected.size.height - 64.0).abs() < 0.01,
                    "native full reserved box allows only affine f32 precision: {expected:?}"
                );
            } else {
                assert_eq!(
                    expected.size,
                    Size {
                        width: 80.0,
                        height: 64.0
                    },
                    "native callback receives the actual full reserved box"
                );
            }
            let visible = projected[0];
            assert_eq!(visible.size.width, 80.0);
            assert!(
                visible.size.height > 60.0 && visible.size.height <= 64.0,
                "existing vertical fragment clip is preserved"
            );
            assert!(
                expected.origin.x >= 0.0
                    && expected.origin.x + 80.0 < width as f32
                    && expected.origin.y >= 0.0
                    && expected.origin.y + 64.0 < 300.0,
                "actual preview box lies inside the viewport"
            );
            let following = f9f_body_area(&h, &handle, |area| {
                area.view_transform_probe_for_test(1).unwrap()
            });
            if wrapped {
                assert!(expected.origin.y>following.window_origin.y+following.entry_height+1.0,"wrapped original must move past the actual following committed paragraph: {expected:?}, {following:?}");
            }
            let point = openapp_geo::Point::new(expected.origin.x + 77.0, expected.origin.y + 32.0);
            assert!(
                point.x > visible.origin.x
                    && point.x < visible.origin.x + visible.size.width
                    && point.y > visible.origin.y
                    && point.y < visible.origin.y + visible.size.height,
                "native hover point lies inside the actual paint clip"
            );
            let following_point = openapp_geo::Point::new(
                following.window_origin.x + 5.0,
                following.window_origin.y + following.entry_height * 0.5,
            );
            h.mouse_move(following_point);
            h.tick_until_idle();
            let following_hit = hover.target().expect("actual following paragraph hover");
            assert_eq!(
                following_hit.block_index, 1,
                "actual following committed paragraph keeps its original native owner"
            );
            assert!(following_hit.object.is_none() && following_hit.cell.is_none());
            h.mouse_move(point);
            h.tick_until_idle();
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(
                model.borrow_untracked().full_text(),
                source,
                "MouseMove observes provisional hit without native MouseDown commit"
            );
            assert!(f9f_body_area(&h, &handle, |area| area.preedit_for_test()).is_some());
            let target = hover.target();
            let after_calls = calls.get();
            let after_pixels = h.framebuffer_rgba();
            let blue = count(&after_pixels, [20, 60, 200, 255]);
            let painted = fills.records()[first_fill..]
                .iter()
                .rev()
                .find(|fill| fill.color == Color::rgb(20, 60, 200))
                .map(|fill| fill.rect);
            let geometry_matches = painted.is_some_and(|painted| {
                (painted.origin.x - expected.origin.x).abs() < 0.01
                    && (painted.origin.y - expected.origin.y).abs() < 0.01
                    && (painted.size.width - expected.size.width).abs() < 0.01
                    && (painted.size.height - expected.size.height).abs() < 0.01
            });
            dump(&mut h, "preedit");
            if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                std::fs::write(std::path::PathBuf::from(out).join(format!("f9f-body-{caption}-geometry.txt")),format!("before={before:?}\nactual_cached_placeholder={expected:?}\nactual_visible_clip={visible:?}\nfollowing={following:?}\npoint={point:?}\nhover={target:?}\noriginal_id={id:?}\ncalls_before={before_calls}\ncalls_after={after_calls}\nblue_before={before_blue}\nblue_after={blue}\nactual_fill={painted:?}\ngeometry_matches={geometry_matches}\nmodel_version_unchanged=true\nmasking=if object ink is absent or misplaced, hover mismatch is recorded but not claimed independently visible\n")).unwrap();
            }
            assert!(after_calls>before_calls,"body preedit must retain actual object callback while current cached metadata reserves the object");
            assert!(geometry_matches,"body preedit must paint at actual cached placeholder instead of committed geometry");
            assert!(
                blue > 100,
                "real native object pixels remain during composition"
            );
            assert_eq!(target.and_then(|target|target.object),Some(id),"body preedit hover must resolve the original object through its actual visible placeholder");
            if blink {
                for _ in 0..3 {
                    h.tick();
                }
                let committed = f9f_body_area(&h, &handle, |area| {
                    area.view_transform_probe_for_test(0).unwrap()
                });
                let bottom = committed.window_origin.y + committed.entry_height;
                let caret = handle.caret_rect_signal().peek().unwrap();
                assert!(h.partial_repaint_engaged());
                assert_eq!(h.snapshot().scale_factor(), 1.0);
                assert!(caret.origin.y>bottom+12.0&&expected.origin.y>bottom+12.0,"actual cached preview/caret must be wholly below committed body plus cull overscan: {caret:?}, {expected:?}, {bottom}");
                assert!((caret.origin.x-expected.origin.x).abs()<0.01&&expected.origin.x.fract().abs()<0.001,"actual object-leading caret allows an independent interior pixel in native damage");
                let before_pixels = h.framebuffer_rgba();
                let before = h.focused_caret_visible().expect("focused real body caret");
                assert!(
                    before,
                    "actual focused body caret starts visible after composition"
                );
                let mut toggle_calls = calls.get();
                for _ in 0..5 {
                    toggle_calls = calls.get();
                    h.advance(std::time::Duration::from_millis(300));
                    if h.focused_caret_visible() != Some(before) {
                        break;
                    }
                }
                assert_ne!(
                    h.focused_caret_visible()
                        .expect("body retains caret focus during composition"),
                    before,
                    "real caret timer must toggle"
                );
                let damage = h.last_damage_rects();
                assert!(!damage.is_empty());
                assert!(!h.last_frame_was_full_clear());
                assert!(damage.iter().all(|r|r.origin.y>bottom+8.0&&r.origin.x>=0.0&&r.origin.y>=0.0&&r.origin.x+r.size.width<=width as f32&&r.origin.y+r.size.height<=300.0),"actual retained-surface narrow damage must exclude committed body band: {damage:?}, bottom={bottom}");
                let ink = |pixels: &[u8]| {
                    damage
                        .iter()
                        .flat_map(|r| {
                            (r.origin.y.ceil() as usize
                                ..(r.origin.y + r.size.height).floor() as usize)
                                .flat_map(move |y| {
                                    (r.origin.x.ceil() as usize
                                        ..(r.origin.x + r.size.width).floor() as usize)
                                        .map(move |x| (y * width as usize + x) * 4)
                                })
                        })
                        .filter(|&i| pixels[i..i + 4] == [20, 60, 200, 255])
                        .count()
                };
                let before_inside = ink(&before_pixels);
                let after_pixels = h.framebuffer_rgba();
                let after_inside = ink(&after_pixels);
                let after_calls = calls.get();
                assert!(before_inside>4,"real blue object interior must initially occupy the ACTUAL eventual damage, excluding a retained-pixel mask");
                assert_eq!(model.borrow_untracked().version(), version);
                assert_eq!(model.borrow_untracked().full_text(), source);
                assert!(f9f_body_area(&h, &handle, |area| area.preedit_for_test()).is_some());
                dump(&mut h, "blink");
                if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                    std::fs::write(std::path::PathBuf::from(out).join("f9f-body-preview-blink-damage.txt"),format!("committed_bottom={bottom}\nactual_object={expected:?}\nactual_caret={caret:?}\nactual_damage={damage:?}\nexact_toggle_calls_before={toggle_calls}\nexact_toggle_calls_after={after_calls}\nblue_before_inside_damage={before_inside}\nblue_after_inside_damage={after_inside}\nfull_clear=false\nmodel_unchanged=true\ncomposition_retained=true\n")).unwrap();
                }
                assert!(after_inside>4,"wrapped body preview blink must retain real blue interiors INSIDE actual damage");
            }
        });
    }
    #[test]
    fn f9f_continuous_body_preedit_retains_actual_object_callback_and_hover() {
        f9f_body_preedit_original(false, false, false);
    }
    #[test]
    fn f9f_wrapped_body_preedit_past_following_paragraph_uses_actual_object() {
        f9f_body_preedit_original(false, true, false);
    }
    #[test]
    fn f9f_paged_body_preedit_uses_actual_cached_object_geometry() {
        f9f_body_preedit_original(true, false, false);
    }

    #[test]
    fn f9f_wrapped_body_preview_survives_lower_native_blink_damage() {
        f9f_body_preedit_original(false, true, true);
    }

    // Existing-API original candidate; outcome unobserved until admitted controller.
    #[test]
    fn wrapped_body_preview_remains_painted_after_original_entry_scrolls_above_viewport() {
        openapp_widgets_testkit::on_main(|| {
            use openapp_widget::Styled as _;
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            openapp_text::install_default_text_model_registry_factory();
            let mut document = RichDocModel::new();
            document.insert_text(DocCaret::start(), " tail");
            let (_, original_id) = document.insert_object(DocCaret::start(), Rc::new(()));
            for index in 0..24 {
                document
                    .push_paragraph(&format!("following paragraph {index}"), RichStyle::plain());
            }
            let model = openapp_text::SharedRichDocModel::new(document);
            let calls = Rc::new(Cell::new(0));
            let hover = DocHoverReporter::new();
            let area = crate::rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .object_renderer(BodyPreeditObject(calls.clone()))
                .with_hover_reporter(hover.clone());
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 240.0,
                height: 300.0,
            })
            .unpainted()
            .install(
                WidgetApp::new_once(move || WidgetApp::root(area))
                    .theme(openapp_signals::Signal::new(Theme::light())),
            );
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            h.observe_native_fills(fills.clone());
            h.tick_until_idle();
            let committed = fills
                .records()
                .iter()
                .rev()
                .find(|fill| fill.color == Color::rgb(20, 60, 200))
                .copied()
                .expect("original native blue payload before composition")
                .rect;
            h.click_at(openapp_geo::Point::new(
                committed.origin.x + 77.0,
                committed.origin.y + 32.0,
            ));
            h.tick_until_idle();
            handle.set_caret(DocCaret::start());
            h.tick_until_idle();
            let version = model.borrow_untracked().version();
            let source = model.borrow_untracked().full_text();
            let preedit = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda "
                .repeat(4)
                + "lambda lambda ";
            h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                preedit: preedit.clone(),
                cursor: Some((preedit.len(), preedit.len())),
            });
            h.tick_until_idle();
            let shaped = f9f_body_area(&h, &handle, |area| {
                area.preedit_paragraph_for_test().unwrap()
            });
            let slots = shaped.placeholder_rects();
            assert_eq!(slots.len(), 1);
            assert!(
                (slots[0].size.width - 80.0).abs() < 0.01
                    && (slots[0].size.height - 64.0).abs() < 0.01
            );
            let expected_before = f9f_body_area(&h, &handle, |area| {
                area.projected_entry_rect_for_test(0, slots[0]).unwrap().0
            });
            let blue_in = |pixels: &[u8], rect: Rect<Committed>| {
                let left = (rect.origin.x + 2.0).ceil() as usize;
                let right = (rect.origin.x + rect.size.width - 2.0).floor() as usize;
                let top = (rect.origin.y + 2.0).ceil() as usize;
                let bottom = (rect.origin.y + rect.size.height - 2.0).floor() as usize;
                (top..bottom)
                    .flat_map(|y| (left..right).map(move |x| (y * 240 + x) * 4))
                    .filter(|&offset| pixels[offset..offset + 4] == [20, 60, 200, 255])
                    .count()
            };
            assert!(
                expected_before.origin.y >= 0.0
                    && expected_before.origin.y + expected_before.size.height < 300.0
            );
            assert!(
                blue_in(&h.framebuffer_rgba(), expected_before) > 100,
                "actual original blue preview before native scroll"
            );
            openapp_widgets_testkit::dump::dump(&mut h, "f9f-body-offscreen-preedit-before")
                .unwrap();
            let caret_before = handle.caret();
            let calls_before = calls.get();
            h.scroll_at(openapp_geo::Point::new(230.0, 290.0), 0.0, 120.0);
            h.tick_until_idle();
            let probe = f9f_body_area(&h, &handle, |area| {
                area.view_transform_probe_for_test(0).unwrap()
            });
            let expected = f9f_body_area(&h, &handle, |area| {
                area.projected_entry_rect_for_test(0, slots[0]).unwrap().0
            });
            assert!(
                probe.window_origin.y + probe.entry_height < -8.0,
                "actual committed owner must be wholly above the visible viewport"
            );
            assert!(expected.origin.x>=0.0&&expected.origin.x+expected.size.width<240.0&&expected.origin.y>8.0&&expected.origin.y+expected.size.height<292.0,
            "existing cached native preview remains fully visible after actual scroll: {expected:?}");
            assert!(f9f_body_area(&h, &handle, |area| area.preedit_for_test()).is_some());
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(model.borrow_untracked().full_text(), source);
            assert_eq!(h.snapshot().scale_factor(), 1.0);
            let before_hover = h.framebuffer_rgba();
            let left = (expected.origin.x + 2.0).ceil() as usize;
            let right = (expected.origin.x + expected.size.width - 2.0).floor() as usize;
            let top = (expected.origin.y + 2.0).ceil() as usize;
            let bottom = (expected.origin.y + expected.size.height - 2.0).floor() as usize;
            let painted_point = (top..bottom).rev().find_map(|y| {
                (left..right).rev().find_map(|x| {
                    let offset = (y * 240 + x) * 4;
                    (before_hover[offset..offset + 4] == [20, 60, 200, 255])
                        .then_some(openapp_geo::Point::new(x as f32 + 0.5, y as f32 + 0.5))
                })
            });
            let hover_point_was_native_blue = painted_point.is_some();
            let point = painted_point.unwrap_or(openapp_geo::Point::new(
                expected.origin.x + 77.0,
                expected.origin.y + 32.0,
            ));
            h.mouse_move(point);
            h.tick_until_idle();
            assert!(f9f_body_area(&h, &handle, |area| area.preedit_for_test()).is_some());
            assert_eq!(model.borrow_untracked().version(), version);
            assert_eq!(model.borrow_untracked().full_text(), source);
            assert_eq!(
                handle.caret(),
                caret_before,
                "native scroll and hover preserve the composition owner"
            );
            let pixels = blue_in(&h.framebuffer_rgba(), expected);
            let calls_after = calls.get();
            let hit = hover.target();
            let hover_masked = pixels <= 100;
            openapp_widgets_testkit::dump::dump(&mut h, "f9f-body-offscreen-after-scroll").unwrap();
            if let Some(out) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
                std::fs::write(std::path::PathBuf::from(out).join("f9f-body-offscreen-native-geometry.txt"),format!(
                "original_id={original_id:?}\nactual_before_preview={expected_before:?}\nactual_after_preview={expected:?}\ncommitted_owner={probe:?}\nblue_inside_actual_preview={pixels}\ncallback_before={calls_before}\ncallback_after={calls_after}\nactual_native_hover_point={point:?}\nhover_point_was_native_blue={hover_point_was_native_blue}\nhover={hit:?}\nmodel_unchanged=true\ncomposition_retained=true\nhover_masked={hover_masked}\n")).unwrap();
            }
            assert!(pixels>100,"actual blue cached preview remains painted after its committed owner scrolls above the viewport");
            assert!(hover_point_was_native_blue, "visible hover original requires an actual original-blue native interior at its real mouse point");
            assert_eq!(
                hit.and_then(|target| target.object),
                Some(original_id),
                "actual visible offscreen preview must retain its original object hover owner"
            );
        });
    }

    #[test]
    fn repeated_header_snapshot_retains_only_actual_prefix_and_body_payloads_after_source_retirement(
    ) {
        openapp_widgets_testkit::on_main(|| {
            let records = Rc::new(RefCell::new(Vec::new()));
            let (snapshot, weak, ids) = {
                let mut model = RichDocModel::new();
                model.push_table(8, 1);
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(300.0)
                        .with_page_height(165.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                assert!(model.set_table_header_rows(0, 2));
                let mut weak = Vec::new();
                let mut ids = Vec::new();
                for row in 0..8 {
                    assert!(model.resize_row(0, row, 40.0));
                    let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
                    let payload: Rc<dyn Any> = Rc::new(row as u64);
                    weak.push(Rc::downgrade(&payload));
                    ids.push(cell.paras[0].text.insert_object(BytePos(0), payload));
                    assert!(model.set_table_cell(0, openapp_model::CellAddr::new(row, 0), cell));
                }
                let registry = EmbedRendererRegistry::new();
                let renderer: Rc<dyn DocObjectRenderer> = Rc::new(Object(records.clone()));
                let (index, pages) = prepare(&model, &registry, Some(renderer.as_ref()));
                let slice = &pages.pages()[2].slices[0];
                assert_eq!(slice.table_rows, Some(4..5));
                assert_eq!(slice.repeated_table_rows, Some(0..2));
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                let snapshot = Rc::new(
                    DocContentSnapshot::from_prepared(
                        &model,
                        &index,
                        &pages,
                        2..3,
                        None,
                        &theme,
                        &registry,
                        Some(renderer),
                    )
                    .expect("valid native fixture page preparation"),
                );
                (snapshot, weak, ids)
            };
            openapp_signals::SignalRuntime::drain_graveyard();
            for (row, payload) in weak.iter().enumerate() {
                assert_eq!(payload.upgrade().is_some(),[0,1,4].contains(&row),"retain only captured original prefix/body membership, not the min..max gap at row{row}");
            }
            let BlockLayoutKind::Table(rows) = &snapshot.entries[0].layout.kind else {
                panic!("actual original table")
            };
            for row in [0, 1, 4] {
                assert_eq!(rows[row].cells[0].paras[0].object_ids, vec![ids[row]]);
            }
            let (frame, painted) = render(
                Program::Snapshot(snapshot.clone(), 0, Rect::new(13.0, 17.0, 300.0, 165.0)),
                "f9b-frozen-header-prefix-and-row4",
            );
            assert!(painted);
            assert!(count(&frame, [170, 31, 223, 255]) > 900);
            assert!(records.borrow().iter().all(|row| [0, 1, 4].contains(row)));
            for row in [0, 1, 4] {
                assert!(records.borrow().contains(&row));
            }
            drop(snapshot);
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(weak.iter().all(|payload| payload.upgrade().is_none()));
        });
    }

    #[test]
    fn repeated_header_explicit_prefix_body_receipt_paints_original_payloads_without_recarving() {
        openapp_widgets_testkit::on_main(|| {
            let records = Rc::new(RefCell::new(Vec::new()));
            let (snapshot, weak, ids) = {
                let mut model = RichDocModel::new();
                let table = model.push_table(8, 1);
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(300.0)
                        .with_page_height(165.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                assert!(model.set_table_header_rows(0, 2));
                let mut weak = Vec::new();
                let mut ids = Vec::new();
                for row in 0..8 {
                    assert!(model.resize_row(0, row, 40.0));
                    let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
                    let payload: Rc<dyn Any> = Rc::new(row as u64);
                    weak.push(Rc::downgrade(&payload));
                    ids.push(cell.paras[0].text.insert_object(BytePos(0), payload));
                    assert!(model.set_table_cell(0, openapp_model::CellAddr::new(row, 0), cell));
                }
                let registry = EmbedRendererRegistry::new();
                let renderer: Rc<dyn DocObjectRenderer> = Rc::new(Object(records.clone()));
                let (index, pages) = prepare(&model, &registry, Some(renderer.as_ref()));
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                let mut snapshot = DocContentSnapshot::from_prepared(
                    &model,
                    &index,
                    &pages,
                    0..1,
                    None,
                    &theme,
                    &registry,
                    Some(renderer),
                )
                .expect("valid native fixture page preparation");
                assert!(
                    snapshot
                        .entries
                        .iter()
                        .any(|entry| entry.layout.id == table),
                    "actual original prepared table, independent of row/header carving"
                );
                // A valid explicit consumer receipt, rather than pages[2]/engine assertions.
                snapshot.pages[0].slices = vec![openapp_text::BlockSlice::new(table)
                    .with_table_rows(Some(4..5))
                    .with_repeated_table_rows(Some(0..2))
                    .with_height(
                        3.0 * 40.0 + 4.0 * openapp_text::DocLayoutIndex::new().table_rule_width(),
                    )];
                // The SAME actual production resource collector consumes this legal receipt.
                snapshot.entries[0].resources =
                    ContentResources::for_pages(&model, 0, &index.entries()[0], &snapshot.pages)
                        .expect("valid prepared original cell membership");
                (Rc::new(snapshot), weak, ids)
            };
            openapp_signals::SignalRuntime::drain_graveyard();
            for (row, payload) in weak.iter().enumerate() {
                assert_eq!(payload.upgrade().is_some(), [0, 1, 4].contains(&row));
            }
            let BlockLayoutKind::Table(rows) = &snapshot.entries[0].layout.kind else {
                panic!("original prepared table")
            };
            for row in [0, 1, 4] {
                assert_eq!(rows[row].cells[0].paras[0].object_ids, vec![ids[row]]);
            }
            let (frame, painted) = render(
                Program::Snapshot(snapshot.clone(), 0, Rect::new(13.0, 17.0, 300.0, 165.0)),
                "f9b-explicit-header-prefix-and-row4",
            );
            let ink = count(&frame, [170, 31, 223, 255]);
            let actual = records.borrow().clone();
            eprintln!("F9B_EXPLICIT_PREFIX_METRICS native_painted={painted} purple_ink={ink} actual_original_payloads={actual:?}");
            // Evaluate both actual oracles before asserting so one cannot hide the other.
            assert!(painted && ink>900 && actual.iter().all(|row|[0,1,4].contains(row))
            && [0,1,4].iter().all(|row|actual.contains(row)), "explicit prefix/body original payloads and native ink must survive independently of engine");
            drop(snapshot);
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(weak.iter().all(|payload| payload.upgrade().is_none()));
        });
    }

    mod page_regions;

    #[test]
    fn f5b_named_paragraph_insets_match_direct_native_snapshot_ink_after_owners_retire() {
        openapp_widgets_testkit::on_main(|| {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let mut direct = RichDocModel::new();
            assert!(direct.set_page_setup(setup().with_column_count(1)));
            direct.push_paragraph(
                "MMMMMMMM",
                RichStyle::plain()
                    .with_bold(true)
                    .with_color(Some(Color::rgb(17, 77, 213))),
            );
            let props = openapp_text::ParagraphProps::default().with_indents(
                openapp_text::ParagraphIndents::default()
                    .with_left(-12.0)
                    .with_right(24.0)
                    .with_first_line(0.0),
            );
            let mut named = direct.clone();
            direct.set_paragraph_props(0, props);
            let id = named
                .create_paragraph_style(
                    openapp_text::DocParagraphStyle::new("Native insets".into())
                        .with_tab_stops(Default::default())
                        .with_paragraph(props)
                        .with_character(RichStyle::plain()),
                )
                .unwrap();
            let address = named
                .address_of(openapp_text::ResolvedDocAddress::Document {
                    caret: DocCaret {
                        block: 0,
                        pos: BytePos(0),
                    },
                    affinity: openapp_text::Affinity::Downstream,
                })
                .unwrap();
            assert!(named
                .bind_paragraph_style(openapp_text::DocSelection::new(address), Some(&id))
                .unwrap());
            assert_eq!(named.paragraph(0).props().indents, Default::default());
            let registry = EmbedRendererRegistry::new();
            let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
            let snapshot = |model: &RichDocModel| {
                let (index, pages) = prepare(model, &registry, None);
                Rc::new(
                    DocContentSnapshot::from_prepared(
                        model,
                        &index,
                        &pages,
                        0..1,
                        None,
                        &theme,
                        &registry,
                        None,
                    )
                    .unwrap(),
                )
            };
            let expected = snapshot(&direct);
            let carried = snapshot(&named);
            let (reference, valid) = render(
                Program::Snapshot(expected, 0, destination()),
                "f5b-native-direct-negative-insets",
            );
            assert!(valid);
            assert!(
                reference
                    .chunks_exact(4)
                    .filter(|p| *p == [17, 77, 213, 255])
                    .count()
                    > 40,
                "original native reference colored glyphs are actually visible"
            );
            let first_ink = reference
                .chunks_exact(4)
                .enumerate()
                .filter(|(_, p)| *p == [17, 77, 213, 255])
                .map(|(i, _)| i % 340)
                .min()
                .unwrap();
            let original_column_left =
                destination().origin.x + direct.page_setup().column_rect(0).unwrap().origin.x;
            assert!(
                (first_ink as f32) < original_column_left - 4.0,
                "actual original native glyph ink extends into the legal physical left margin"
            );
            let (actual, valid) = render(
                Program::Snapshot(carried.clone(), 0, destination()),
                "f5b-native-named-negative-insets",
            );
            assert!(valid);
            assert_eq!(actual,reference,"named default and direct native inset must keep exactly the same original clipped glyph ink");
            drop(direct);
            drop(named);
            drop(registry);
            let (retired, valid) = render(
                Program::Snapshot(carried, 0, destination()),
                "f5b-native-named-insets-retired",
            );
            assert!(valid);
            assert_eq!(retired, actual);
        });
    }
    #[test]
    fn f9e_frozen_authored_fill_edges_and_object_ink_survive_model_and_layout_retirement() {
        openapp_widgets_testkit::on_main(|| {
            let calls = Rc::new(RefCell::new(Vec::new()));
            let (frozen, before, payload_weak) = {
                let mut model = RichDocModel::new();
                let mut page = setup();
                page.column_count = 1;
                assert!(model.set_page_setup(page));
                model.push_table(1, 1);
                assert!(model.resize_row(0, 0, 100.0));
                let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
                cell.props = openapp_text::DocCellProps::default()
                    .with_fill(Some(Color::rgb(21, 167, 73)))
                    .with_borders(openapp_text::DocCellBorders::default().with_right(
                        openapp_text::DocCellBorder::Solid {
                            color: Color::rgb(13, 67, 221),
                            width: 6.0,
                        },
                    ));
                let payload: Rc<dyn Any> = Rc::new(40_u64);
                let weak = Rc::downgrade(&payload);
                cell.paras[0].text.insert_object(BytePos(0), payload);
                assert!(model.set_table_cell(0, openapp_model::CellAddr::new(0, 0), cell));
                let registry = EmbedRendererRegistry::new();
                let renderer: Rc<dyn DocObjectRenderer> = Rc::new(Object(calls.clone()));
                let (index, pages) = prepare(&model, &registry, Some(renderer.as_ref()));
                assert_eq!(pages.pages().len(), 1);
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                let frozen = Rc::new(
                    DocContentSnapshot::from_prepared(
                        &model,
                        &index,
                        &pages,
                        0..1,
                        None,
                        &theme,
                        &registry,
                        Some(renderer),
                    )
                    .expect("valid prepared authored cell fixture"),
                );
                let (before, painted) = render(
                    Program::Snapshot(frozen.clone(), 0, destination()),
                    "f9e-frozen-authored-before",
                );
                assert!(painted);
                assert!(model.set_table_cell_props(
                    0,
                    openapp_model::CellAddr::new(0, 0),
                    openapp_text::DocCellProps::default()
                ));
                (frozen, before, weak)
            };
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(payload_weak.upgrade().is_some());
            let (after, painted) = render(
                Program::Snapshot(frozen.clone(), 0, destination()),
                "f9e-frozen-authored-retired",
            );
            assert!(painted);
            assert_eq!(
                before, after,
                "authored immutable pixels do not consult later model props or retired owners"
            );
            assert!(
                !calls.borrow().is_empty() && calls.borrow().iter().all(|id| *id == 40),
                "original typed object callback survives the same shared snapshot path"
            );
            assert!(
                count(&after, [170, 31, 223, 255]) > 100,
                "actual object ink stays above cell fill"
            );
            drop(frozen);
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(payload_weak.upgrade().is_none());
            assert!(
                count(&after, [21, 167, 73, 255]) > 1000,
                "authored fill survives native snapshot replay"
            );
            assert!(
                count(&after, [13, 67, 221, 255]) > 150,
                "authored physical edge survives native snapshot replay"
            );
        });
    }

    #[test]
    fn f9e_explicit_frozen_header_seam_keeps_authored_sides_and_sparse_original_payloads() {
        openapp_widgets_testkit::on_main(|| {
            let records = Rc::new(RefCell::new(Vec::new()));
            let (snapshot, weak) = {
                let mut model = RichDocModel::new();
                let table = model.push_table(8, 1);
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(300.0)
                        .with_page_height(165.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                assert!(model.set_table_header_rows(0, 2));
                let mut weak = Vec::new();
                let edge = |color, width| openapp_text::DocCellBorder::Solid { color, width };
                for row in 0..8 {
                    assert!(model.resize_row(0, row, 40.0));
                    let mut cell = StyledParagraphCell::with_text("", RichStyle::plain());
                    let payload: Rc<dyn Any> = Rc::new(row as u64);
                    weak.push(Rc::downgrade(&payload));
                    cell.paras[0].text.insert_object(BytePos(0), payload);
                    if row == 0 {
                        cell.props.fill = Some(Color::rgb(240, 190, 30));
                    }
                    if row == 1 {
                        cell.props.borders.bottom = edge(Color::rgb(220, 14, 7), 4.0);
                    }
                    if row == 2 {
                        cell.props.borders.top = edge(Color::rgb(17, 181, 61), 16.0);
                    }
                    if row == 3 {
                        cell.props.borders.bottom = edge(Color::rgb(17, 181, 61), 16.0);
                    }
                    if row == 4 {
                        cell.props.fill = Some(Color::rgb(21, 167, 73));
                        cell.props.borders.top = edge(Color::rgb(13, 67, 221), 8.0);
                    }
                    assert!(model.set_table_cell(0, openapp_model::CellAddr::new(row, 0), cell));
                }
                let registry = EmbedRendererRegistry::new();
                let renderer: Rc<dyn DocObjectRenderer> = Rc::new(Object(records.clone()));
                let (index, pages) = prepare(&model, &registry, Some(renderer.as_ref()));
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                let mut snapshot = DocContentSnapshot::from_prepared(
                    &model,
                    &index,
                    &pages,
                    0..1,
                    None,
                    &theme,
                    &registry,
                    Some(renderer),
                )
                .expect("valid prepared explicit sparse header fixture");
                snapshot.pages[0].slices = vec![openapp_text::BlockSlice::new(table)
                    .with_table_rows(Some(4..5))
                    .with_repeated_table_rows(Some(0..2))
                    .with_height(
                        3.0 * 40.0 + 4.0 * openapp_text::DocLayoutIndex::new().table_rule_width(),
                    )];
                snapshot.entries[0].resources =
                    ContentResources::for_pages(&model, 0, &index.entries()[0], &snapshot.pages)
                        .expect("valid prepared original cell membership");
                (Rc::new(snapshot), weak)
            };
            openapp_signals::SignalRuntime::drain_graveyard();
            for (row, payload) in weak.iter().enumerate() {
                assert_eq!(payload.upgrade().is_some(), [0, 1, 4].contains(&row));
            }
            let (frame, painted) = render(
                Program::Snapshot(snapshot.clone(), 0, Rect::new(13.0, 17.0, 300.0, 165.0)),
                "f9e-explicit-header-seam-retired",
            );
            let at = |x: usize, y: usize| &frame[4 * (y * 340 + x)..4 * (y * 340 + x) + 4];
            let actual = records.borrow().clone();
            let ink = count(&frame, [170, 31, 223, 255]);
            let seam = at(163, 119).to_vec();
            let header = at(215, 58).to_vec();
            let body = at(215, 140).to_vec();
            assert!(
                painted
                    && ink > 900
                    && actual.iter().all(|row| [0, 1, 4].contains(row))
                    && [0, 1, 4].iter().all(|row| actual.contains(row))
            );
            assert_eq!(seam,vec![13,67,221,255],"actual prefix row1/body row4 blue shared edge beats red; omitted green row2/row3 edges do not participate");
            assert_eq!(header, vec![240, 190, 30, 255]);
            assert_eq!(body, vec![21, 167, 73, 255]);
            drop(snapshot);
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(weak.iter().all(|payload| payload.upgrade().is_none()));
        });
    }

    fn native_first_line_gutter(rtl: bool) {
        openapp_widgets_testkit::on_main(move || {
            let _theme =
                openapp_style::platform_bridge::force_system_theme_for_test(Theme::light());
            let (zero, hanging) = {
                let mut model = RichDocModel::new();
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(220.0)
                        .with_page_height(160.0)
                        .with_margin_top(24.0)
                        .with_margin_right(32.0)
                        .with_margin_bottom(24.0)
                        .with_margin_left(32.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                model.push_paragraph(if rtl { "ש" } else { "M" }, {
                    let mut sync_fixture = RichStyle::plain();
                    sync_fixture.color = Some(Color::rgb(20, 60, 200));
                    sync_fixture
                });
                let registry = EmbedRendererRegistry::new();
                let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
                let capture = |model: &RichDocModel| {
                    let (index, pages) = prepare(model, &registry, None);
                    Rc::new(
                        DocContentSnapshot::from_prepared(
                            model,
                            &index,
                            &pages,
                            0..1,
                            None,
                            &theme,
                            &registry,
                            None,
                        )
                        .unwrap(),
                    )
                };
                let zero = capture(&model);
                model.set_paragraph_props(
                    0,
                    openapp_text::ParagraphProps::default().with_indents(
                        openapp_text::ParagraphIndents::default().with_first_line(-6.0),
                    ),
                );
                (zero, capture(&model))
            };
            let dst = Rect::new(13.0, 17.0, 220.0, 160.0);
            let (before, valid) = render(
                Program::Snapshot(zero, 0, dst),
                &format!("native-first-gutter-zero-rtl-{rtl}"),
            );
            assert!(valid);
            let (after, valid) = render(
                Program::Snapshot(hanging, 0, dst),
                &format!("native-first-gutter-hanging-rtl-{rtl}"),
            );
            assert!(valid);
            let ink = |pixels: &[u8]| {
                pixels
                    .chunks_exact(4)
                    .enumerate()
                    .filter(|(_, p)| p[0] < 60 && p[1] < 100 && p[2] > 130 && p[3] == 255)
                    .map(|(i, _)| ((i % 340) as isize, (i / 340) as isize))
                    .collect::<std::collections::BTreeSet<_>>()
            };
            let before = ink(&before);
            assert!(before.len() > 4);
            let expected = before
                .iter()
                .map(|&(x, y)| (x + if rtl { 6 } else { -6 }, y))
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(
                ink(&after),
                expected,
                "native hanging ink remains complete inside the paper gutter; rtl={rtl}"
            );
        });
    }
    #[test]
    fn native_first_line_hanging_gutter_ltr() {
        native_first_line_gutter(false);
    }
    #[test]
    fn native_first_line_hanging_gutter_rtl() {
        native_first_line_gutter(true);
    }

    // Same detached snapshot owner and native raster path as the existing content
    // controls. Field preparation must supply a frozen original-page value.
    struct NativeFieldSnapshotRenderer(Rc<Cell<usize>>);
    impl DocObjectRenderer for NativeFieldSnapshotRenderer {
        fn layout_key(&self) -> (std::any::TypeId, u64) {
            (std::any::TypeId::of::<Self>(), u64::MAX)
        }
        fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
            self.0.set(self.0.get() + 1);
            Size {
                width: 25.0,
                height: 18.0,
            }
        }
        fn describe(&self, _: &dyn Any) -> String {
            self.0.set(self.0.get() + 1);
            "opaque field".into()
        }
        fn baseline_offset(&self, _: &dyn Any) -> Option<f32> {
            self.0.set(self.0.get() + 1);
            None
        }
        fn paint(
            &self,
            _: &dyn Any,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: Rect<Local>,
        ) {
            self.0.set(self.0.get() + 1);
        }
    }
    #[test]
    fn native_field_page_range_snapshot_freezes_original_tenth_page_after_all_live_owners_die() {
        openapp_widgets_testkit::on_main(|| {
            use openapp_text::{
                Affinity, DocFieldKind, DocSelection, PageRegionBinding, PageRegionRole,
                RegionParagraphContent, ResolvedDocAddress, StyledString,
            };
            let mut model = RichDocModel::new();
            let mut page_setup = setup();
            page_setup.column_count = 1;
            assert!(model.set_page_setup(page_setup));
            for _ in 1..10 {
                model.push_page_break();
                model.push_paragraph("", RichStyle::plain());
            }
            let region = model
                .create_region(vec![RegionParagraphContent::default().with_text(
                    StyledString::with_text(
                        "Page ",
                        RichStyle::plain()
                            .with_bold(true)
                            .with_color(Some(GREEN))
                            .with_font_size(Some(16.0)),
                    ),
                )])
                .unwrap();
            model
                .set_page_region(
                    PageRegionRole::Header,
                    Some(PageRegionBinding::new(region).with_settings(Default::default())),
                )
                .unwrap();
            let number = model
                .address_of(ResolvedDocAddress::Region {
                    region,
                    paragraph: 0,
                    pos: BytePos(5),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let (after, _) = model
                .insert_field_selection(DocSelection::new(number), DocFieldKind::PageNumber)
                .unwrap();
            let total = model
                .edit_text(after, openapp_text::DocTextEdit::Insert("/"))
                .unwrap();
            model
                .insert_field_selection(total, DocFieldKind::TotalPages)
                .unwrap();
            let paragraph = &model.region(region).unwrap().paragraphs()[0];
            let weak: Vec<_> = paragraph
                .text()
                .objects()
                .map(|(_, _, payload)| Rc::downgrade(&payload))
                .collect();
            assert_eq!(weak.len(), 2);
            let calls = Rc::new(Cell::new(0));
            let object: Rc<dyn DocObjectRenderer> =
                Rc::new(NativeFieldSnapshotRenderer(calls.clone()));
            let registry = EmbedRendererRegistry::new();
            let mut index = DocLayoutIndex::new();
            let mut pages = DocPageLayout::new();
            assert!(
                index
                    .prepare_pages(
                        &model,
                        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                        &mut pages,
                        model.page_setup(),
                        registry.seam(),
                        Some(object.as_ref())
                    )
                    .expect("valid original native field preparation"),
                "native field snapshot requires the actual accepted source context"
            );
            assert_eq!(pages.pages().len(), 10);
            let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
            let freeze = |range| {
                Rc::new(
                    DocContentSnapshot::from_prepared(
                        &model,
                        &index,
                        &pages,
                        range,
                        None,
                        &theme,
                        &registry,
                        Some(object.clone()),
                    )
                    .unwrap(),
                )
            };
            let first = freeze(0..1);
            let tenth = freeze(9..10);
            assert_eq!(tenth.pages.len(), 1);
            assert_eq!(tenth.page_start, 9);
            let (one, one_valid) = render(
                Program::Snapshot(first.clone(), 0, destination()),
                "f6b-snapshot-original-first",
            );
            let (ten, ten_valid) = render(
                Program::Snapshot(tenth.clone(), 0, destination()),
                "f6b-snapshot-original-tenth",
            );
            assert!(one_valid && ten_valid);
            let green_mask = |frame: &[u8]| {
                frame
                    .chunks_exact(4)
                    .map(|p| p == [GREEN.r(), GREEN.g(), GREEN.b(), 255])
                    .collect::<Vec<_>>()
            };
            let one_mask = green_mask(&one);
            let ten_mask = green_mask(&ten);
            // "Page " is also green. Require different actual digit ink between
            // identical empty body pages, not merely any green scaffold text.
            assert!(
                one_mask != ten_mask && ten_mask.iter().any(|v| *v),
                "native frozen field snapshots must distinguish physical page ten from page one"
            );
            assert_eq!(
                calls.get(),
                0,
                "native field glyphs never reach opaque application object callbacks"
            );
            {
                let accepted = pages.prepared_fields(0..pages.pages().len()).unwrap();
                assert!(accepted.same_preparation(&pages.prepared_fields(0..pages.pages().len()).unwrap()),
                "pure field projection reads must preserve the SAME accepted native owner even at MAX");
                let slots = index
                    .prepared_preedit_fields(&model, &pages, number)
                    .unwrap();
                let source = &model.region(region).unwrap().paragraphs()[0];
                let mut temporary = source.text().clone();
                assert_eq!(
                    openapp_text::StyledTextModel::replace_styled(
                        &mut temporary,
                        BytePos(0)..BytePos(0),
                        "é ",
                        RichStyle::plain()
                    ),
                    BytePos(3)
                );
                let(original_block,original_body)=index.entries().iter().find_map(|entry|
                entry.shaped().map(|paragraph|(entry.id,Rc::clone(paragraph))))
                .expect("actual original native body paragraph after the structural leading page breaks");
                let original_slots = pages.pages()[9]
                    .region_layout(PageRegionRole::Header)
                    .unwrap()
                    .2[0]
                    .shaped()
                    .unwrap()
                    .placeholder_rects();
                let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
                let current = index
                    .layout_provisional_paragraph_with_fields(
                        &temporary,
                        source.props(),
                        source.formatting(),
                        &base,
                        model.page_setup().content_width(),
                        openapp_text::DocPreeditFieldObjects::new(&slots)
                            .with_renderer(Some(object.as_ref())),
                    )
                    .expect("same accepted original fields produce actual native preview");
                let current_slots = current.placeholder_rects();
                assert_eq!(current_slots.len(), original_slots.len());
                for (current, original) in current_slots.iter().zip(&original_slots) {
                    assert_eq!(current.size.height, original.size.height);
                    // Native rectangles expose f32 endpoints. Translating a slot
                    // changes the subtraction's rounding, even when the accepted
                    // reservation is identical. Bound only that representation
                    // error by adjacent native endpoint values, not pixel slack.
                    let ulp = |value: f32| {
                        let value = value.abs();
                        f32::from_bits(value.to_bits() + 1) - value
                    };
                    let rounding = [
                        current.origin.x,
                        current.origin.x + current.size.width,
                        original.origin.x,
                        original.origin.x + original.size.width,
                    ]
                    .into_iter()
                    .map(ulp)
                    .sum::<f32>();
                    assert!(rounding.is_finite()&&(current.size.width-original.size.width).abs()<=rounding,
                    "shifted UTF8 field retains the original reservation within native endpoint precision: {current:?}, {original:?}, {rounding}");
                }
                assert!(Rc::ptr_eq(&original_body,index.entries().iter().find(|entry|entry.id==original_block).and_then(|entry|entry.shaped()).unwrap()),
                "field provisional source preparation must not reset the original native MAX index");
                assert!(accepted
                    .same_preparation(&pages.prepared_fields(0..pages.pages().len()).unwrap()));
                assert!(index
                    .prepare_pages(
                        &model,
                        &base,
                        &mut pages,
                        model.page_setup(),
                        registry.seam(),
                        Some(object.as_ref())
                    )
                    .unwrap());
                assert!(
                    !accepted
                        .same_preparation(&pages.prepared_fields(0..pages.pages().len()).unwrap()),
                    "the next actual MAX preparing request must replace the accepted field owner"
                );
                assert!(index.layout_provisional_paragraph_with_fields(&temporary,source.props(),source.formatting(),&base,model.page_setup().content_width(),
                openapp_text::DocPreeditFieldObjects::new(&slots).with_renderer(Some(object.as_ref()))).is_none(),
                "an old field input token cannot authorize current native shaping after a fresh MAX preparation");
            }
            let source = model.region(region).unwrap();
            let paragraph = &source.paragraphs()[0];
            let anchor = model
                .address_of(ResolvedDocAddress::Region {
                    region,
                    paragraph: 0,
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let caret = model
                .address_of(ResolvedDocAddress::Region {
                    region,
                    paragraph: 0,
                    pos: paragraph.len(),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let selection = DocSelection::new(caret).with_anchor(Some(anchor));
            let fields = pages.prepared_fields(0..pages.pages().len()).unwrap();
            let copied = model
                .slice_selection_with_fields(selection, Some(&fields), Some(9))
                .unwrap();
            assert_eq!(
                copied.slice().text(),
                paragraph.text().as_str(),
                "native rich paste carrier keeps original field placeholders"
            );
            assert!(
                copied
                    .slice()
                    .payloads()
                    .zip(paragraph.text().objects())
                    .all(|(copy, (_, _, original))| Rc::ptr_eq(copy, &original)),
                "field copy must retain original native semantic payload identity"
            );
            let transfer = copied
                .transfer(|_| panic!("semantic field copy must never describe opaque payloads"));
            assert_eq!(
                transfer.plain, "Page 10/10",
                "native frozen field copy must use actual tenth physical page and whole-plan total"
            );
            let decoded = openapp_text::normalize_html(transfer.html.as_deref().unwrap());
            assert_eq!(decoded.as_str(), "Page 10/10");
            let digit_styles: Vec<_> =
                openapp_text::StyledTextModel::runs_in(&decoded, BytePos(5)..BytePos(7)).collect();
            assert!(!digit_styles.is_empty()&&digit_styles.iter().all(|(_,style)|style.color==Some(GREEN)&&style.font_size==Some(16.0)),
            "native field HTML must retain source character styling while exporting accepted digits");
            // Changing body pagination leaves this Region's source/object bytes
            // intact. A live source capture must refuse its old page receipt;
            // the already frozen copy/export still owns its original accepted text.
            model.push_page_break();
            model.push_paragraph("", RichStyle::plain());
            let stale = model
                .slice_selection_with_fields(selection, Some(&fields), Some(9))
                .unwrap()
                .transfer(|_| panic!("unavailable semantic field must not invoke opaque describe"));
            assert_eq!(stale.plain,"Page ?/?","native field copy must not reuse an earlier accepted plan after source context changes");
            assert_eq!(
                copied
                    .transfer(|_| panic!("frozen field copy is callback-free"))
                    .plain,
                "Page 10/10"
            );
            assert_eq!(
                model.field_at_address(number),
                Some(DocFieldKind::PageNumber)
            );
            drop(copied);
            drop(fields);
            drop(first);
            drop(model);
            drop(index);
            drop(pages);
            drop(registry);
            drop(object);
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(weak.iter().all(|p| p.upgrade().is_some()));
            let (retired, valid) = render(
                Program::Snapshot(tenth.clone(), 0, destination()),
                "f6b-snapshot-tenth-owners-retired",
            );
            assert!(valid);
            assert_eq!(retired,ten,"original physical page and whole-plan total remain frozen after every live source/preparer/renderer owner dies");
            let (_, invalid) = render(
                Program::Snapshot(tenth.clone(), 1, destination()),
                "f6b-snapshot-tenth-local-page-invalid",
            );
            assert!(!invalid);
            assert_eq!(calls.get(), 0);
            drop(tenth);
            openapp_signals::SignalRuntime::drain_graveyard();
            assert!(
                weak.iter().all(|p| p.upgrade().is_none()),
                "one-page snapshot releases its field source receipts at teardown"
            );
        });
    }
}

#[path = "f6b_continuous_native_tests.rs"]
mod continuous_field_query;
