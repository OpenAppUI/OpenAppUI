use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{dialog, dropdown, modal_dialog, text};
use openapp_widgets_testkit::on_main;

const VIEW: Size = Size {
    width: 600.0,
    height: 400.0,
};

#[test]
fn dialog_titles_follow_live_title_role() {
    on_main(|| {
        for kind in 0..3 {
            let mut rt = Runtime::new(WindowId::MAIN);
            let widget = rt.scope_run(|| -> Box<dyn Widget> {
                if kind == 2 {
                    Box::new(
                        openapp_widgets::form_dialog(Signal::new(true), EmptyFields)
                            .title("Heading"),
                    )
                } else if kind == 1 {
                    Box::new(modal_dialog(Signal::new(true), text("Body")).title("Heading"))
                } else {
                    Box::new(dialog(text("Body")).title("Heading"))
                }
            });
            let (root, _) = rt.insert_dyn_scoped(widget);
            rt.set_root(root);
            let theme = Signal::new(Theme::light());
            rt.subscribe_theme(theme.clone());
            for size in [16.0, 30.0, 18.0] {
                let mut next = Theme::light();
                next.type_scale.title = size;
                theme.set(next);
                SignalRuntime::flush();
                let mut painter = MockPainter::default();
                for _ in 0..3 {
                    rt.tick(&[], VIEW, &mut painter);
                }
                let title = painter
                    .paragraph_records
                    .iter()
                    .find(|p| p.glyph_count == 7)
                    .expect("title painted");
                assert_eq!(
                    title.intrinsic_size.height,
                    crate::line(size),
                    "dialog kind={kind}"
                );
            }
        }
    });
}

#[test]
fn dropdown_trigger_follows_live_body() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| dropdown(Signal::new(0)).option(0, "Choice"));
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        for size in [14.0, 23.0, 16.0] {
            let mut next = Theme::light();
            next.type_scale.body = size;
            theme.set(next);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            for _ in 0..3 {
                rt.tick(&[], VIEW, &mut painter);
            }
            let label = painter
                .paragraph_records
                .iter()
                .find(|p| p.glyph_count == 6)
                .expect("trigger painted");
            assert_eq!(label.intrinsic_size.height, crate::line(size));
        }
    });
}

#[test]
fn editor_base_font_sources_remain_live() {
    use openapp_widget::Styled;
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for kind in 0..3 {
            let source = Signal::new(16.0);
            let mut rt = Runtime::new(WindowId::MAIN);
            let w = rt.scope_run(|| -> Box<dyn Widget> {
                if kind == 0 {
                    Box::new(
                        openapp_widgets::code_area(openapp_text::GapBuffer::from(
                            "Sample".to_string(),
                        ))
                        .font_size(source.clone()),
                    )
                } else {
                    let mut model = openapp_text::RichDocModel::new();
                    model.push_paragraph("Sample", openapp_text::RichStyle::plain());
                    Box::new(
                        openapp_widgets::rich_doc_area_shared(
                            openapp_text::SharedRichDocModel::new(model),
                        )
                        .paged(kind == 2)
                        .font_size(source.clone()),
                    )
                }
            });
            let (root, _) = rt.insert_dyn_scoped(w);
            rt.set_root(root);
            let mut widths = Vec::new();
            for size in [16.0, 28.0, 16.0] {
                source.set(size);
                SignalRuntime::flush();
                let mut p = MockPainter::default();
                for _ in 0..3 {
                    rt.tick(&[], VIEW, &mut p);
                }
                let content = rt
                    .arena()
                    .get(root)
                    .unwrap()
                    .accessibility_text()
                    .expect("editor AX content");
                let run = content
                    .runs
                    .iter()
                    .find(|r| r.text == "Sample")
                    .expect("sample run");
                widths.push(run.bounds.expect("visible run bounds")[2]);
            }
            assert!(widths[1] > widths[0] * 1.5, "editor {kind}: {widths:?}");
            assert_eq!(widths[0], widths[2]);
        }
    });
}

#[test]
fn title_override_survives_builder_order_and_scales_once() {
    on_main(|| {
        let prefs = openapp_style::AccessibilityPreferences::signal();
        let saved = prefs.peek();
        let mut next = saved;
        next.text_scale = 1.5;
        openapp_style::AccessibilityPreferences::set_system_for_test(next);
        for before in [false, true] {
            let size = Signal::new(20.0);
            let mut rt = Runtime::new(WindowId::MAIN);
            let w = rt.scope_run(|| {
                let w = dialog(text("Body"));
                if before {
                    w.title_style(openapp_widget::LabelStyle::new().font_size(size.clone()))
                        .title("Heading")
                } else {
                    w.title("Heading")
                        .title_style(openapp_widget::LabelStyle::new().font_size(size.clone()))
                }
            });
            let (root, _) = rt.insert_dyn_scoped(Box::new(w));
            rt.set_root(root);
            for input in [20.0, 28.0, f32::NAN, 0.0, f32::INFINITY] {
                size.set(input);
                SignalRuntime::flush();
                let mut p = MockPainter::default();
                for _ in 0..3 {
                    rt.tick(&[], VIEW, &mut p);
                }
                let title = p
                    .paragraph_records
                    .iter()
                    .find(|r| r.glyph_count == 7)
                    .expect("title");
                let expected = if input.is_finite() && input > 0.0 {
                    input
                } else {
                    16.0
                };
                assert_eq!(title.intrinsic_size.height, crate::line(expected * 1.5));
            }
        }
        openapp_style::AccessibilityPreferences::set_system_for_test(saved);
    });
}

#[test]
fn manual_ui_label_tracks_live_spacing() {
    use openapp_widget::Styled;
    on_main(|| {
        let spacing = Signal::new(0.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            openapp_widgets::column()
                .letter_spacing(spacing.clone())
                .child(openapp_widgets::Badge::label("12345"))
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        let mut widths = Vec::new();
        for value in [0.0, 5.0, 0.0] {
            spacing.set(value);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            for _ in 0..3 {
                rt.tick(&[], VIEW, &mut p);
            }
            rt.paint(&mut p);
            widths.push(
                p.paragraph_records
                    .iter()
                    .find(|r| r.glyph_count == 5)
                    .unwrap_or_else(|| {
                        panic!(
                            "spacing={value} badge records {:?}, bounds {:?}",
                            p.paragraph_records,
                            rt.bounds_snapshot_for_test()
                        )
                    })
                    .intrinsic_size
                    .width,
            );
        }
        assert!(widths[1] > widths[0] + 15.0, "{widths:?}");
        assert_eq!(widths[0], widths[2]);
    });
}

#[test]
fn sheet_committed_and_editor_fonts_scale_together() {
    use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
    use openapp_platform::{Key, Modifiers};
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let prefs = openapp_style::AccessibilityPreferences::signal();
        let saved = prefs.peek();
        let mut a = saved;
        a.text_scale = 1.5;
        openapp_style::AccessibilityPreferences::set_system_for_test(a);
        let mut rt = Runtime::new(WindowId::MAIN);
        let m = SparseGridModel::new();
        m.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("Sample".into())),
        );
        let w = rt.scope_run(|| {
            openapp_widgets::SheetView::new(m)
                .row_axis(openapp_grid::engine::AxisMetrics::new(3, 50.0))
                .col_axis(openapp_grid::engine::AxisMetrics::new(3, 160.0))
        });
        let (root, handle) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        rt.focus_mut().focus(handle);
        let mut p = MockPainter::default();
        for _ in 0..3 {
            rt.tick(&[], VIEW, &mut p);
        }
        let committed = p
            .paragraph_records
            .iter()
            .find(|r| r.glyph_count == 6)
            .expect("committed")
            .intrinsic_size;
        rt.tick(
            &[openapp_platform::input_recipe::KeyDown {
                key: Key::F2,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()],
            VIEW,
            &mut MockPainter::default(),
        );
        assert_eq!(rt.grid_editor_mount_count(), 1);
        let mut p = MockPainter::default();
        for _ in 0..3 {
            rt.tick(&[], VIEW, &mut p);
        }
        // Force paint after the editor's focus/geometry has settled.
        rt.paint(&mut p);
        let editing = p
            .paragraph_records
            .iter()
            .find(|r| r.glyph_count == 6)
            .expect("editor")
            .intrinsic_size;
        assert_eq!(committed, editing);
        openapp_style::AccessibilityPreferences::set_system_for_test(saved);
    });
}

#[test]
fn rich_document_handle_shares_live_base_and_preserves_paragraph_override() {
    use openapp_widget::Styled;
    on_main(|| {
        let source = Signal::new(18.0);
        let mut model = openapp_text::RichDocModel::new();
        model.push_paragraph("Sample", openapp_text::RichStyle::plain());
        let area =
            openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model));
        let handle = area.handle(); // deliberately before the builder
        let area = area.font_size(source.clone());
        let mut rt = Runtime::new(WindowId::MAIN);
        let (root, _) = rt.insert_dyn_scoped(Box::new(area));
        rt.set_root(root);
        for (input, expected) in [
            (18.0, 18.0),
            (31.0, 31.0),
            (f32::NAN, 16.0),
            (0.0, 16.0),
            (f32::INFINITY, 16.0),
        ] {
            source.set(input);
            SignalRuntime::flush();
            assert_eq!(handle.caret_format().paragraph_font_size, Some(expected));
            rt.tick(&[], VIEW, &mut MockPainter::default());
        }
        handle.set_paragraph_font_size(Some(22.0));
        source.set(34.0);
        SignalRuntime::flush();
        assert_eq!(handle.caret_format().paragraph_font_size, Some(22.0));
    });
}

#[test]
fn sheet_font_source_updates_open_editor_and_survives_reopening() {
    use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
    use openapp_platform::{Key, Modifiers};
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let size = Signal::new(18.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let m = SparseGridModel::new();
        m.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("Sample".into())),
        );
        let w = rt.scope_run(|| {
            openapp_widgets::SheetView::new(m)
                .cell_style(openapp_widget::InkSurfaceStyle::new().font_size(size.clone()))
                .row_axis(openapp_grid::engine::AxisMetrics::new(3, 60.0))
                .col_axis(openapp_grid::engine::AxisMetrics::new(3, 180.0))
        });
        let (root, handle) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        rt.focus_mut().focus(handle);
        let key = |key| {
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        };
        for input in [18.0, 28.0, f32::NAN] {
            size.set(input);
            SignalRuntime::flush();
            let expected = if input.is_finite() { input } else { 13.0 };
            if rt.grid_editor_mount_count() == 1 {
                let mut p = MockPainter::default();
                rt.tick(&[], VIEW, &mut p);
                let r = p
                    .paragraph_records
                    .iter()
                    .rev()
                    .find(|p| p.glyph_count == 6)
                    .expect("live editor source update");
                assert_eq!(r.intrinsic_size.height, crate::line(expected));
            }
            for open in [false, true] {
                let event = if open {
                    vec![key(Key::F2)]
                } else {
                    vec![key(Key::Escape)]
                };
                let mut p = MockPainter::default();
                rt.tick(&event, VIEW, &mut p);
                for _ in 0..3 {
                    rt.tick(&[], VIEW, &mut p);
                }
                rt.paint(&mut p);
                let r = p
                    .paragraph_records
                    .iter()
                    .rev()
                    .find(|p| p.glyph_count == 6)
                    .expect("cell text");
                assert_eq!(r.intrinsic_size.height, crate::line(expected));
                assert_eq!(rt.grid_editor_mount_count(), usize::from(open));
            }
        }
    });
}

struct EmptyFields;
impl openapp_widgets::FormFields for EmptyFields {
    type Values = ();
    fn fields(&self) -> Vec<openapp_widgets::FormField> {
        vec![]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), openapp_widgets::FormError> {
        Ok(())
    }
}

#[test]
fn direct_line_height_and_word_spacing_sources_remain_live() {
    use openapp_widget::Styled;
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for field in [false, true] {
            let line = Signal::new(1.0);
            let words = Signal::new(0.0);
            let mut rt = Runtime::new(WindowId::MAIN);
            let w = rt.scope_run(|| -> Box<dyn Widget> {
                if field {
                    Box::new(
                        openapp_widgets::text_field(openapp_text::GapBuffer::from(
                            "Two words".to_string(),
                        ))
                        .line_height(line.clone())
                        .word_spacing(words.clone())
                        .build(),
                    )
                } else {
                    Box::new(
                        text("Two words")
                            .line_height(line.clone())
                            .word_spacing(words.clone()),
                    )
                }
            });
            let (root, _) = rt.insert_dyn_scoped(w);
            rt.set_root(root);
            let mut sizes = Vec::new();
            for changed in [false, true, false] {
                line.set(if changed { 2.0 } else { 1.0 });
                words.set(if changed { 12.0 } else { 0.0 });
                SignalRuntime::flush();
                let mut p = MockPainter::default();
                for _ in 0..3 {
                    rt.tick(&[], VIEW, &mut p);
                }
                sizes.push(
                    p.paragraph_records
                        .iter()
                        .find(|r| r.glyph_count == 9)
                        .expect("text")
                        .intrinsic_size,
                );
            }
            assert!(sizes[1].width >= sizes[0].width + 11.0);
            assert!(sizes[1].height > sizes[0].height * 1.5);
            assert_eq!(sizes[0], sizes[2]);
        }
    });
}

#[test]
fn inherited_default_valued_line_height_matches_direct_override() {
    use openapp_widget::Styled;
    on_main(|| {
        let line = Signal::new(1.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            openapp_widgets::column()
                .line_height(line.clone())
                .child(text("Parent"))
                .child(text("Local").line_height(line.clone()))
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        for value in [1.0, 1.2, 2.0, 1.2] {
            line.set(value);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            for _ in 0..3 {
                rt.tick(&[], VIEW, &mut p);
            }
            let inherited = p
                .paragraph_records
                .iter()
                .find(|r| r.glyph_count == 6)
                .expect("inherited text");
            let direct = p
                .paragraph_records
                .iter()
                .find(|r| r.glyph_count == 5)
                .expect("direct text");
            assert_eq!(
                inherited.intrinsic_size.height, direct.intrinsic_size.height,
                "line height {value}"
            );
        }
    });
}
