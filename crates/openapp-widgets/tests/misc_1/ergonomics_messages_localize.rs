//! PR #230 note 6: NumberField's own user-facing words (the numeric policy's parse
//! errors, the refused-write and required-value errors, the mixed / empty
//! selection placeholders) come from the widget catalog like `form_support`'s,
//! so a German UI never shows the English source text. Each arm runs under the
//! bundled catalog with a German locale service and requires a non-empty
//! message that is neither the English literal nor an echoed catalog key.
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_geo::Locale;
use openapp_signals::{AggregateBinding, EditSession, Signal, SignalRuntime};
use openapp_widget::Widget;
use openapp_widgets::{number_field, NumberInputPolicy};

fn under_german<R>(body: impl FnOnce() -> R) -> R {
    openapp_widgets::install_bundled_widget_catalog();
    let service = openapp_i18n::install_locale_service(Locale::DE);
    let out = body();
    drop(service);
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
        .expect("register locale owner");
    registry
        .reset_selected(&["openapp_i18n::locale_service::signals"])
        .expect("reset locale after teardown");
    out
}

fn assert_localized(what: &str, english: &str, got: Option<&str>) {
    let got = got.unwrap_or_else(|| panic!("{what}: no message published"));
    assert!(!got.trim().is_empty(), "{what}: empty message");
    assert_ne!(got, english, "{what}: the English source text under de");
    assert!(
        !got.starts_with("number-field-"),
        "{what}: the catalog key echoed instead of a translation: {got:?}"
    );
}

#[test]
fn policy_parse_errors_follow_the_widget_catalog() {
    openapp_test_worker::on_main(|| {
        under_german(|| {
            let default = NumberInputPolicy::<f64>::default().parse("abc", &Locale::DE);
            assert_localized(
                "default parse",
                "Invalid number",
                default.as_ref().err().map(|e| e.message()),
            );
            let unit = NumberInputPolicy::<f64>::unit("mm").parse("abc mm", &Locale::DE);
            assert_localized(
                "unit parse",
                "Invalid number",
                unit.as_ref().err().map(|e| e.message()),
            );
            let infinite =
                NumberInputPolicy::<f64>::new(|_, _| Ok(f64::INFINITY), |_, _, _, _| String::new())
                    .parse("1e999", &Locale::DE);
            assert_localized(
                "non-finite parse",
                "Number must be finite",
                infinite.as_ref().err().map(|e| e.message()),
            );
        });
    });
}

#[test]
fn field_errors_follow_the_widget_catalog() {
    openapp_test_worker::on_main(|| {
        under_german(|| {
            // A session write refused by a concurrent change.
            let value = Signal::new(5_i32);
            let edit = EditSession::new(value.clone());
            let field = number_field(edit.clone());
            value.set(20);
            field.set_text_for_test("7".into());
            field.commit_text_for_test();
            SignalRuntime::flush();
            assert_localized(
                "refused write",
                "The edit could not be applied",
                field.input_error_signal().peek().as_deref(),
            );

            // An emptied required number that retains its invalid draft.
            let plain = Signal::new(3_f64);
            let field = number_field(plain.clone())
                .input_policy(NumberInputPolicy::default().retain_invalid(true));
            field.set_text_for_test(String::new());
            field.commit_text_for_test();
            SignalRuntime::flush();
            assert_localized(
                "required value",
                "A number is required",
                field.input_error_signal().peek().as_deref(),
            );
        });
    });
}

#[test]
fn aggregate_placeholders_follow_the_widget_catalog() {
    openapp_test_worker::on_main(|| {
        under_german(|| {
            let rows = Signal::new(vec![(1, 10_f64), (2, 20.)]);
            let selected = Signal::new(vec![1, 2]);
            let property = AggregateBinding::new(
                rows.clone(),
                selected.read_only(),
                |r: &(i32, f64)| r.0,
                |r| r.1,
                |r, v| r.1 = v,
            );
            let field = number_field(property.clone());
            let placeholder = || {
                let node = Widget::accessibility(&field).expect("NumberField publishes");
                ax_node_to_accesskit(&node).placeholder().map(str::to_owned)
            };
            assert_localized("mixed", "Multiple values", placeholder().as_deref());
            selected.set(Vec::new());
            SignalRuntime::flush();
            assert_localized("empty", "No selection", placeholder().as_deref());
        });
    });
}
