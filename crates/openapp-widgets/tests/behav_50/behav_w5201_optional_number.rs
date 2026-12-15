//! Optional numeric values survive actual editor dispatch and stepping.
use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_widget::{Accessible, Sizable, WidgetApp};
use openapp_widgets::number_field;
use openapp_widgets_testkit::{on_main, MountSpec, NumberFieldProbe};

#[test]
fn an_empty_number_starts_empty_and_a_real_clear_publishes_none() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new(None::<i32>);
        let field = number_field(value.clone())
            .placeholder("Quantity")
            .accessibility_label("Count")
            .width(180.0);
        let text = field.text_signal_for_test();
        let app = WidgetApp::new_once(|| WidgetApp::root(field));
        let mut h = MountSpec::new(Size {
            width: 220.0,
            height: 100.0,
        })
        .unpainted()
        .install(app);
        h.tick();
        assert_eq!(value.peek(), None);
        assert_eq!(text.peek(), "", "no numeric seed exists on the first frame");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/codex-batch9/w5-201/frames/empty");
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &root, None).unwrap();
        value.set(Some(42));
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(text.peek(), "42");
        openapp_widgets_testkit::harness_input::clear_focused_text(
            &mut h,
            openapp_geo::Platform::current(),
        );
        assert_eq!(
            value.peek(),
            None,
            "Backspace publishes absence before any blur or submit"
        );
        assert_eq!(text.peek(), "");
        h.press_key(openapp_platform::Key::Enter);
        assert_eq!(
            value.peek(),
            None,
            "committing an empty number never restores a seed"
        );
    });
}

#[test]
fn either_step_from_none_establishes_the_declared_origin_before_adding_a_step() {
    on_main(|| {
        for (minimum, origin, expected) in
            [(None, None, 0), (Some(7), None, 7), (Some(7), Some(12), 12)]
        {
            for up in [true, false] {
                let value = Signal::new(None::<i32>);
                let mut field = number_field(value.clone()).step(3);
                if let Some(minimum) = minimum {
                    field = field.min(minimum);
                }
                if let Some(origin) = origin {
                    field = field.origin(origin);
                }
                if up {
                    field.probe_step_up();
                } else {
                    field.probe_step_down();
                }
                assert_eq!(
                    value.peek(),
                    Some(expected),
                    "the first step establishes the origin"
                );
                if up {
                    field.probe_step_up();
                } else {
                    field.probe_step_down();
                }
                assert_eq!(
                    value.peek(),
                    Some(if up {
                        expected + 3
                    } else {
                        (expected - 3).max(minimum.unwrap_or(i32::MIN))
                    })
                );
            }
        }
    });
}
