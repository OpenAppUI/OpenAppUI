//! A `NumberField` binds app state the way every value control does: a plain
//! `Signal<T>` binds directly (no two-effect bridge to `Signal<Option<T>>`),
//! and an optional number still binds `Signal<Option<T>>`.

use crate::public_baseline::{declarations, lines};

#[test]
fn a_plain_number_signal_binds_a_number_field() {
    let mut failures = Vec::new();
    for item in ["openapp::number_field", "openapp::NumberField::new"] {
        for line in declarations(item)
            .iter()
            .filter(|line| line.contains(": fn"))
        {
            if line.contains("value: openapp::Signal<option::Option<T>>") {
                failures.push(format!("{item} binds only Signal<Option<T>>: {line}"));
            }
        }
    }
    let lines = lines();
    let plain = lines.iter().any(|line| {
        line.contains("convert::From<openapp::Signal<T>>")
            && line.contains("for openapp::NumberBinding<T>")
    });
    if !plain {
        failures.push("no `From<Signal<T>>` binding for a NumberField".into());
    }
    let optional = lines.iter().any(|line| {
        line.contains("convert::From<openapp::Signal<option::Option<T>>>")
            && line.contains("for openapp::NumberBinding<T>")
    });
    if !optional {
        failures.push("no `From<Signal<Option<T>>>` binding for an optional NumberField".into());
    }
    assert!(
        failures.is_empty(),
        "NumberField bindings:\n{}",
        failures.join("\n")
    );
}

/// A plain number binds directly: the field shows it, an external write moves
/// the text, and clearing the field writes nothing — committing the empty
/// field shows the bound value again (a plain number has no "no value").
#[test]
fn a_plain_number_binds_directly_and_a_cleared_commit_restores_it() {
    use openapp_widget::{Accessible, Sizable, WidgetApp};
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = openapp_signals::Signal::new(42_i32);
        let field = openapp_widgets::number_field(value.clone())
            .accessibility_label("Count")
            .width(180.0);
        let text = field.text_signal_for_test();
        let app = WidgetApp::new_once(|| WidgetApp::root(field));
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 220.0,
            height: 100.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..2 {
            h.tick();
        }
        assert_eq!(text.peek(), "42", "the bound plain number seeds the field");
        value.set(7);
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(text.peek(), "7", "an external write reaches the field");
        openapp_widgets_testkit::harness_input::clear_focused_text(
            &mut h,
            openapp_geo::Platform::current(),
        );
        assert_eq!(value.peek(), 7, "clearing a plain number writes nothing");
        h.press_key(openapp_platform::Key::Enter);
        for _ in 0..2 {
            h.tick();
        }
        assert_eq!(
            value.peek(),
            7,
            "committing an emptied plain number keeps the value"
        );
        assert_eq!(
            text.peek(),
            "7",
            "committing an emptied plain number shows the bound value again"
        );
    });
}

/// `number_field(&signal)` binds like every other value control: a signal or
/// a signal binding is taken by reference, plain or optional.
#[test]
fn a_number_field_binds_a_borrowed_signal_or_binding() {
    use openapp_signals::{Signal, SignalBinding};
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let plain = Signal::new(3_i32);
        let field = openapp_widgets::number_field(&plain);
        field.set_text_for_test("8".into());
        field.commit_text_for_test();
        assert_eq!(plain.peek(), 8, "a borrowed plain signal is written");

        let optional = Signal::new(Some(1.5_f64));
        let field = openapp_widgets::number_field(&optional);
        field.set_text_for_test(String::new());
        field.commit_text_for_test();
        assert_eq!(optional.peek(), None, "a borrowed optional signal clears");

        let pair = Signal::new((1_i64, 2_i64));
        let second: SignalBinding<i64> = pair.project(|p| p.1, |p, next| p.1 = next);
        let field = openapp_widgets::number_field(&second);
        field.set_text_for_test("20".into());
        field.commit_text_for_test();
        assert_eq!(pair.peek(), (1, 20), "a borrowed binding is written");

        let maybe: SignalBinding<Option<i64>> = Signal::new(Some(4_i64)).into();
        let field = openapp_widgets::number_field(&maybe);
        field.set_text_for_test("5".into());
        field.commit_text_for_test();
        assert_eq!(maybe.peek(), Some(5));
    });
}
