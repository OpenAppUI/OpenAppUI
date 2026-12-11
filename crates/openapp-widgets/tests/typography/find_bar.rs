use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Paragraph;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, text_field_bound};
use openapp_widgets_testkit::on_main;
#[test]
fn runtime_find_bar_follows_theme_roles() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.set_find_bar(openapp_widgets::find_bar_surface);
        let root = rt.scope_run(|| {
            Box::new(column().child(text_field_bound(Signal::new("haystack".to_owned())).build()))
                as Box<dyn Widget>
        });
        let (root, _) = rt.insert_dyn_scoped(root);
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        let view = Size {
            width: 800.,
            height: 400.,
        };
        rt.layout(view);
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".into()),
                modifiers: Modifiers::NONE.with_accelerator(true).with_alt(true),
                repeat: false,
            }
            .build(),
        );
        assert!(rt.popup_stack_depth() > 0, "runtime FindBar must open");
        rt.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "a".into() }.build());
        for size in [18., 20.] {
            let mut t = Theme::light();
            t.type_scale.small = size;
            t.type_scale.caption = size + 1.;
            t.type_scale.body = size + 2.;
            theme.set(t);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(&[], view, &mut p);
            rt.tick(&[], view, &mut p);
            assert!(
                p.paragraph_records.iter().any(
                    |r| r.glyph_count == 7 && r.intrinsic_size.height == crate::line(size + 2.)
                ),
                "Replace action follows Body: {:?}",
                p.paragraph_records
                    .iter()
                    .map(|r| (r.glyph_count, r.intrinsic_size.height))
                    .collect::<Vec<_>>()
            );
            assert!(
                p.paragraph_records
                    .iter()
                    .any(|r| r.intrinsic_size.height == crate::line(size)),
                "query/placeholder follows Small"
            );
            assert!(
                p.paragraph_records
                    .iter()
                    .any(|r| r.intrinsic_size.height == crate::line(size + 1.)),
                "counter follows Caption"
            );
        }
    });
}

fn open(rt: &mut Runtime) {
    rt.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".into()),
            modifiers: Modifiers::NONE.with_accelerator(true).with_alt(true),
            repeat: false,
        }
        .build(),
    );
    assert!(rt.popup_stack_depth() > 0);
    rt.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "a".into() }.build());
}
fn configured(scale: f32) {
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let prefs = openapp_style::AccessibilityPreferences::signal();
        let saved = prefs.peek();
        let mut a = saved;
        a.text_scale = scale;
        openapp_style::AccessibilityPreferences::set_system_for_test(a);
        let query = Signal::new(18.0);
        let replace = Signal::new(19.0);
        let counter = Signal::new(16.0);
        let action = Signal::new(17.0);
        let config = openapp_widget::FindBarStyles::default()
            .with_search_field(openapp_widget::InkSurfaceStyle::new().font_size(query.clone()))
            .with_replace_field(openapp_widget::InkSurfaceStyle::new().font_size(replace.clone()))
            .with_counter(openapp_widget::LabelStyle::new().font_size(counter.clone()))
            .with_replace_button(openapp_widget::InkSurfaceStyle::new().font_size(action.clone()));
        let document = Signal::new("haystack".to_owned());
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.set_find_bar(openapp_widgets::find_bar_surface);
        assert!(rt.set_find_bar_styles(config));
        let root = rt.scope_run(|| {
            Box::new(column().child(text_field_bound(document.clone()).build())) as Box<dyn Widget>
        });
        let (root, _) = rt.insert_dyn_scoped(root);
        rt.set_root(root);
        let mut t = Theme::light();
        t.type_scale.small = 15.;
        t.type_scale.caption = 12.;
        let theme = Signal::new(t);
        rt.subscribe_theme(theme);
        let view = Size {
            width: 800.,
            height: 400.,
        };
        rt.layout(view);
        open(&mut rt);
        for input in [18.0_f32, 22., f32::NAN, 0., f32::INFINITY] {
            query.set(input);
            replace.set(if input.is_finite() && input > 0. {
                input + 1.
            } else {
                input
            });
            counter.set(if input.is_finite() && input > 0. {
                input - 2.
            } else {
                input
            });
            action.set(if input.is_finite() && input > 0. {
                input - 1.
            } else {
                input
            });
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(&[], view, &mut p);
            rt.tick(&[], view, &mut p);
            let valid = input.is_finite() && input > 0.;
            let q = (if valid { input } else { 15. }) * scale;
            let r = (if valid { input + 1. } else { 15. }) * scale;
            let c = (if valid { input - 2. } else { 12. }) * scale;
            let b = (if valid { input - 1. } else { 14. }) * scale;
            // One R15 line box for all four parts (card w5-172: the find bar's
            // fields take the one line-height rule — a carried line height,
            // else R15's box — and their empty state is their own placeholder
            // in that box).
            for size in [q, r, c, b] {
                let expected = crate::line(size);
                assert!(
                    p.paragraph_records
                        .iter()
                        .any(|p| p.intrinsic_size.height == expected),
                    "configured font {size} must reach paint: {:?}",
                    p.paragraph_records
                        .iter()
                        .map(|p| (p.glyph_count, p.intrinsic_size.height))
                        .collect::<Vec<_>>()
                );
            }
            let button = rt
                .find_bar_region_rect_for_test(openapp_widget::FindBarRegion::ReplaceBtn, true)
                .expect("Replace button");
            let action_size = openapp_text::LaidOutParagraph::from_simple_string_weighted(
                "Replace",
                b,
                openapp_style::ComputedStyle::from_theme(&Theme::light()).ink(&Theme::light()),
                openapp_text::FontWeight::Medium,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size();
            let label = p
                .paragraph_records
                .iter()
                .find(|r| r.glyph_count == 7 && r.intrinsic_size == action_size)
                .expect("Replace label");
            assert!(
                label.origin.x >= button.origin.x
                    && label.origin.x + label.intrinsic_size.width
                        <= button.origin.x + button.size.width + 0.01,
                "action width must fit its label: button={button:?} label={label:?} input={input}"
            );
            let caret = rt
                .focused_caret_window_rect_for_test()
                .expect("query caret");
            // w5-172: the caret spans the field's LINE BOX at the query font
            // (R15's box).
            assert!(
                (caret.size.height - crate::line(q)).abs() < 1.1,
                "caret follows query font: {caret:?} expected {}",
                crate::line(q)
            );
        }
        // The replacement editor shares its own font with caret/IME geometry.
        replace.set(21.0);
        rt.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        rt.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Z".into() }.build());
        SignalRuntime::flush();
        let mut p = MockPainter::default();
        rt.tick(&[], view, &mut p);
        rt.tick(&[], view, &mut p);
        let caret = rt
            .focused_caret_window_rect_for_test()
            .expect("replacement caret");
        // w5-172: the line box at the replacement font (R15's box).
        assert!(
            (caret.size.height - crate::line(21. * scale)).abs() < 1.1,
            "replacement caret follows its source: {caret:?}"
        );
        let rect = rt
            .find_bar_region_rect_for_test(openapp_widget::FindBarRegion::ReplaceBtn, true)
            .unwrap();
        let pos = openapp_geo::Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        SignalRuntime::flush();
        assert!(
            document.peek().contains('Z'),
            "resized Replace target edits the real document"
        );
        // Reconfigure the open presenter, then dismiss and reopen; the new source survives.
        let fresh = Signal::new(20.0);
        assert!(rt
            .set_find_bar_styles(openapp_widget::FindBarStyles::default().with_search_field(
                openapp_widget::InkSurfaceStyle::new().font_size(fresh.clone())
            )));
        for reopen in [false, true] {
            if reopen {
                rt.dispatch_event(&{
                    let __w606_input_0 = Key::Escape;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build()
                });
                open(&mut rt);
            }
            fresh.set(if reopen { 24. } else { 20. });
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(&[], view, &mut p);
            rt.tick(&[], view, &mut p);
            // w5-172: the search text's line box at the fresh font (R15's
            // box).
            let expected = crate::line(if reopen { 24. } else { 20. } * scale);
            assert!(p
                .paragraph_records
                .iter()
                .any(|p| (p.intrinsic_size.height - expected).abs() < 1.1));
        }
        openapp_style::AccessibilityPreferences::set_system_for_test(saved);
    });
}
#[test]
fn runtime_find_bar_live_configuration() {
    configured(1.)
}
#[test]
fn runtime_find_bar_scales_once() {
    configured(1.5)
}
