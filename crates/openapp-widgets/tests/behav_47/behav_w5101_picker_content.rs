//! Picker opt-in uses the same kind for the chosen value, candidates and templates.
use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, TextKind};
use openapp_signals::Signal;
use openapp_style::{TextDecoration, TextTransform};
use openapp_widget::{Accessible, Sizable, Widget, WidgetApp};
use openapp_widgets::{combobox, container, dropdown, font_picker, text, text_field, Styled};
use openapp_widgets_testkit::on_main;
#[derive(Clone, Copy)]
enum Picker {
    Combo,
    ComboTemplate,
    Drop,
    Font,
}
fn build(which: Picker, content: bool, local: bool) -> Box<dyn Widget> {
    match which {
        Picker::Combo | Picker::ComboTemplate => {
            let mut widget = combobox(Signal::new("readme.md".to_owned()))
                .options(Signal::new(vec!["readme.md".to_owned()]))
                .option_label(String::clone)
                .accessibility_label("Picker")
                .width(240.0)
                .height(openapp_style::stock_literals::CLOSED_FIELD_ROW);
            if matches!(which, Picker::ComboTemplate) {
                // A template's local declaration belongs to that leaf.
                widget = widget.option_renderer(move |value, _| {
                    let leaf = text(value.clone());
                    Box::new(if local {
                        leaf.text_transform(TextTransform::Uppercase)
                            .text_decoration(TextDecoration::Underline)
                    } else {
                        leaf
                    })
                });
            }
            if content {
                widget = widget.content();
            }
            if local {
                widget = widget
                    .text_transform(TextTransform::Uppercase)
                    .text_decoration(TextDecoration::Underline);
            }
            Box::new(widget)
        }
        Picker::Drop => {
            let mut widget = dropdown(Signal::new(1u8))
                .option(1, "readme.md")
                .accessibility_label("Picker")
                .width(240.0)
                .height(openapp_style::stock_literals::CLOSED_FIELD_ROW);
            if content {
                widget = widget.content();
            }
            if local {
                widget = widget
                    .text_transform(TextTransform::Uppercase)
                    .text_decoration(TextDecoration::Underline);
            }
            Box::new(widget)
        }
        Picker::Font => {
            let mut widget = font_picker(Signal::new("Georgia".to_owned()))
                .families(vec!["Georgia".to_owned()])
                .accessibility_label("Picker")
                .width(240.0)
                .height(openapp_style::stock_literals::CLOSED_FIELD_ROW);
            if content {
                widget = widget.content();
            }
            if local {
                widget = widget
                    .text_transform(TextTransform::Uppercase)
                    .text_decoration(TextDecoration::Underline);
            }
            Box::new(widget)
        }
    }
}
fn capture(which: Picker, content: bool, local: bool, open: bool) -> MockPainter {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            container()
                .height(260.0)
                .text_transform(TextTransform::Uppercase)
                .text_decoration(TextDecoration::Underline)
                .body(build(which, content, local)),
        )
    });
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 380.0,
            height: 260.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    if open {
        let hit = harness
            .ax_hits()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("Picker"))
            .expect("named picker");
        let bounds = hit.bounds.expect("laid out picker");
        harness.click_at(openapp_geo::Point::new(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.5,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            harness
                .app()
                .runtime(harness.window_id())
                .unwrap()
                .popup_stack_topmost_id()
                .is_some(),
            "fixture must open a real popup"
        );
    }
    let window = harness.window_id();
    let runtime = harness.app_mut().runtime_mut(window).unwrap();
    runtime.mark_root_paint_dirty_window_scoped();
    let mut paint = MockPainter::new();
    runtime.paint(&mut paint);
    paint
}
fn check(which: Picker) {
    on_main(move || {
        let value = if matches!(which, Picker::Font) {
            "Georgia"
        } else {
            "readme.md"
        };
        for open in [false, true] {
            let label = capture(which, false, false, open);
            let content = capture(which, true, false, open);
            let local = capture(which, true, true, open);
            for (paint, expected, kind, decoration) in [
                (
                    &label,
                    value.to_uppercase(),
                    TextKind::Label,
                    Some(TextDecoration::Underline.cache_discriminant()),
                ),
                (&content, value.to_owned(), TextKind::Content, None),
                (
                    &local,
                    value.to_uppercase(),
                    TextKind::Content,
                    Some(TextDecoration::Underline.cache_discriminant()),
                ),
            ] {
                let keys: Vec<_> = paint
                    .paragraph_records()
                    .iter()
                    .filter_map(|record| record.cache_key.as_ref())
                    .filter(|key| {
                        key.paragraph_inputs_for_test()
                            .0
                            .eq_ignore_ascii_case(value)
                    })
                    .collect();
                assert!(keys.len() >= if open { 2 } else { 1 }, "chosen value and open candidate must both paint (kind={kind:?}, open={open:?}): {}; records={:?}", keys.len(), paint.paragraph_records().iter().filter_map(|p| p.cache_key.as_ref()).map(|key| key.paragraph_inputs_for_test().0).collect::<Vec<_>>());
                for key in keys {
                    assert_eq!(
                        key.paragraph_inputs_for_test().0,
                        expected,
                        "picker spelling (kind={kind:?}, open={open:?})"
                    );
                    assert_eq!(key.paragraph_text_kind_for_test(), kind);
                    assert_eq!(key.paragraph_decoration_for_test(), decoration);
                }
            }
        }
    });
}
#[test]
fn combobox_opt_in_controls_trigger_and_candidate() {
    check(Picker::Combo);
}
#[test]
fn combobox_template_obeys_host_kind() {
    check(Picker::ComboTemplate);
}
#[test]
fn dropdown_opt_in_controls_trigger_and_candidate() {
    check(Picker::Drop);
}
#[test]
fn font_picker_opt_in_keeps_preview_kind() {
    check(Picker::Font);
}
#[test]
fn field_explicit_content_and_local_declarations_share_the_editor_cascade() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        for (content, local) in [(false, false), (true, false), (true, true)] {
            let app = WidgetApp::new_once(move || {
                let field = text_field(openapp_text::GapBuffer::from("readme.md".to_owned()));
                let field = if content {
                    field.text_kind(TextKind::Content)
                } else {
                    field
                };
                let field = if local {
                    field
                        .text_transform(TextTransform::Uppercase)
                        .text_decoration(TextDecoration::Underline)
                } else {
                    field
                };
                WidgetApp::root(
                    container()
                        .text_transform(TextTransform::Uppercase)
                        .text_decoration(TextDecoration::Underline)
                        .body(field.build()),
                )
            });
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 300.0,
                    height: 100.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let window = harness.window_id();
            let runtime = harness.app_mut().runtime_mut(window).unwrap();
            runtime.mark_root_paint_dirty_window_scoped();
            let mut paint = MockPainter::new();
            runtime.paint(&mut paint);
            let keys: Vec<_> = paint
                .paragraph_records()
                .iter()
                .filter_map(|record| record.cache_key.as_ref())
                .filter(|key| {
                    key.paragraph_inputs_for_test()
                        .0
                        .eq_ignore_ascii_case("readme.md")
                })
                .collect();
            assert_eq!(keys.len(), 1);
            let key = keys[0];
            assert_eq!(
                key.paragraph_inputs_for_test().0,
                if content && !local {
                    "readme.md"
                } else {
                    "README.MD"
                }
            );
            assert_eq!(
                key.paragraph_text_kind_for_test(),
                if content {
                    TextKind::Content
                } else {
                    TextKind::Label
                }
            );
            assert_eq!(
                key.paragraph_decoration_for_test(),
                if content && !local {
                    None
                } else {
                    Some(TextDecoration::Underline.cache_discriminant())
                }
            );
        }
    });
}

#[test]
fn content_template_keeps_host_and_leaf_declarations_distinct() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                container().height(260.0).body(
                    combobox(Signal::new("readme.md".to_owned()))
                        .options(Signal::new(vec!["readme.md".to_owned()]))
                        .option_label(String::clone)
                        .option_renderer(|value, _| Box::new(text(value.clone())))
                        .content()
                        .text_transform(TextTransform::Uppercase)
                        .text_decoration(TextDecoration::Underline)
                        .accessibility_label("Picker")
                        .width(240.0)
                        .height(openapp_style::stock_literals::CLOSED_FIELD_ROW),
                ),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 380.0,
                height: 260.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let hit = harness
            .ax_hits()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("Picker"))
            .unwrap();
        let bounds = hit.bounds.unwrap();
        harness.click_at(openapp_geo::Point::new(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.5,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let window = harness.window_id();
        let runtime = harness.app_mut().runtime_mut(window).unwrap();
        assert!(runtime.popup_stack_topmost_id().is_some());
        runtime.mark_root_paint_dirty_window_scoped();
        let mut paint = MockPainter::new();
        runtime.paint(&mut paint);
        let keys: Vec<_> = paint
            .paragraph_records()
            .iter()
            .filter_map(|record| record.cache_key.as_ref())
            .filter(|key| {
                key.paragraph_inputs_for_test()
                    .0
                    .eq_ignore_ascii_case("readme.md")
            })
            .collect();
        assert_eq!(keys.len(), 2);
        assert!(keys
            .iter()
            .all(|key| key.paragraph_text_kind_for_test() == TextKind::Content));
        assert!(
            keys.iter()
                .any(|key| key.paragraph_inputs_for_test().0 == "README.MD"
                    && key.paragraph_decoration_for_test()
                        == Some(TextDecoration::Underline.cache_discriminant())),
            "trigger owns the host declaration"
        );
        assert!(
            keys.iter()
                .any(|key| key.paragraph_inputs_for_test().0 == "readme.md"
                    && key.paragraph_decoration_for_test().is_none()),
            "template leaf must not inherit the host declaration"
        );
    });
}

#[test]
fn content_pickers_keep_the_reading_scale_and_preview_face() {
    on_main(|| {
        let saved = openapp_style::AccessibilityPreferences::signal().peek();
        struct Restore(openapp_style::AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(saved);
        for which in [
            Picker::Combo,
            Picker::ComboTemplate,
            Picker::Drop,
            Picker::Font,
        ] {
            let sizes = |paint: &MockPainter| {
                let value = if matches!(which, Picker::Font) {
                    "Georgia"
                } else {
                    "readme.md"
                };
                let mut values: Vec<_> = paint
                    .paragraph_records()
                    .iter()
                    .filter_map(|record| record.cache_key.as_ref())
                    .filter(|key| key.paragraph_inputs_for_test().0 == value)
                    .map(|key| key.paragraph_inputs_for_test().2)
                    .collect();
                values.sort_unstable();
                values
            };
            let mut prefs = saved;
            prefs.text_scale = 1.0;
            openapp_style::AccessibilityPreferences::set_system_for_test(prefs);
            let base = capture(which, true, false, true);
            let before = sizes(&base);
            if matches!(which, Picker::Font) {
                assert!(
                    base.paragraph_records()
                        .iter()
                        .filter_map(|record| record.cache_key.as_ref())
                        .any(|key| key.paragraph_inputs_for_test().1 == "Georgia"),
                    "content must retain the requested preview face"
                );
            }
            prefs.text_scale = 1.5;
            openapp_style::AccessibilityPreferences::set_system_for_test(prefs);
            let after = sizes(&capture(which, true, false, true));
            assert_eq!(before.len(), 2);
            assert_eq!(after.len(), 2);
            for (ordinary, scaled) in before.into_iter().zip(after) {
                assert!(
                    (scaled as f32 - ordinary as f32 * 1.5).abs() <= 1.0,
                    "reading scale exactly once: {ordinary} -> {scaled}"
                );
            }
        }
    });
}

#[test]
fn explicit_template_label_wins_over_the_collection_default() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        for explicit in [false, true] {
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(
                    container()
                        .text_transform(TextTransform::Uppercase)
                        .text_decoration(TextDecoration::Underline)
                        .body(
                            openapp_widgets::list_view(
                                openapp_model::VecModel::from(vec!["readme.md".to_owned()]),
                                move |value: &String, _| {
                                    let leaf = text(value.clone());
                                    if explicit {
                                        leaf.text_kind(TextKind::Label)
                                    } else {
                                        leaf
                                    }
                                },
                            )
                            .height(60.0),
                        ),
                )
            });
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 320.0,
                    height: 120.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let window = harness.window_id();
            let runtime = harness.app_mut().runtime_mut(window).unwrap();
            runtime.mark_root_paint_dirty_window_scoped();
            let mut paint = MockPainter::new();
            runtime.paint(&mut paint);
            let keys: Vec<_> = paint
                .paragraph_records()
                .iter()
                .filter_map(|record| record.cache_key.as_ref())
                .filter(|key| {
                    key.paragraph_inputs_for_test()
                        .0
                        .eq_ignore_ascii_case("readme.md")
                })
                .collect();
            assert_eq!(keys.len(), 1);
            assert_eq!(
                keys[0].paragraph_inputs_for_test().0,
                if explicit { "README.MD" } else { "readme.md" }
            );
            assert_eq!(
                keys[0].paragraph_text_kind_for_test(),
                if explicit {
                    TextKind::Label
                } else {
                    TextKind::Content
                }
            );
            assert_eq!(
                keys[0].paragraph_decoration_for_test(),
                if explicit {
                    Some(TextDecoration::Underline.cache_discriminant())
                } else {
                    None
                }
            );
        }
    });
}

#[test]
fn native_row_field_and_picker_evidence() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        for scoped in [false, true] {
            let app = WidgetApp::new_once(move || {
                let root = container().height(300.0).padding(12.0).body(
                    openapp_widgets::column()
                        .gap(8.0)
                        .child(openapp_widgets::button("Header label").height(32.0))
                        .child(
                            openapp_widgets::list_view(
                                openapp_model::VecModel::from(vec!["readme.md".to_owned()]),
                                |value: &String, _| text(value.clone()),
                            )
                            .height(40.0),
                        )
                        .child(
                            text_field(openapp_text::GapBuffer::from("readme.md".to_owned()))
                                .spellcheck(false)
                                .text_kind(TextKind::Content)
                                .build()
                                .height(32.0),
                        )
                        .child(
                            combobox(Signal::new("readme.md".to_owned()))
                                .options(Signal::new(vec!["readme.md".to_owned()]))
                                .option_label(String::clone)
                                .content()
                                .accessibility_label("Picker")
                                .height(openapp_style::stock_literals::CLOSED_FIELD_ROW),
                        ),
                );
                WidgetApp::root(if scoped {
                    root.text_transform(TextTransform::Uppercase)
                        .text_decoration(TextDecoration::Underline)
                } else {
                    root
                })
            })
            .theme(Signal::new(openapp_style::Theme::light()));
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 360.0,
                    height: 300.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            if let Ok(directory) = std::env::var("W5101_EVIDENCE_DIR") {
                let directory = std::path::PathBuf::from(directory);
                std::fs::create_dir_all(&directory).unwrap();
                openapp_widgets_testkit::dump::dump_with_traces(
                    &mut harness,
                    &directory.join(if scoped { "scoped" } else { "stock" }),
                    None,
                )
                .expect("evidence dump");
            }
            assert!(
                harness.count_window_ink(8) > 1000,
                "native fixture must paint real ink"
            );
        }
    });
}
