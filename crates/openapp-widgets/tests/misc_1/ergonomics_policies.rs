use openapp_signals::{Signal, SignalRuntime};
use openapp_widgets::{
    number_field, Locale, Number, NumberInputError, NumberInputErrorKind, NumberInputPolicy,
};

fn millimetres() -> NumberInputPolicy<f64> {
    NumberInputPolicy::new(
        |raw, locale| {
            let raw = raw.trim().strip_suffix("mm").ok_or_else(|| {
                NumberInputError::new(NumberInputErrorKind::Rejected, "Expected a value in mm")
            })?;
            f64::parse(raw.trim(), locale).ok_or_else(|| {
                NumberInputError::new(NumberInputErrorKind::Unparsable, "Invalid millimetres")
            })
        },
        |value, locale, precision, grouped| {
            format!("{} mm", value.format_with(locale, precision, grouped))
        },
    )
    .retain_invalid(true)
}

#[test]
fn custom_policy_uses_existing_clamp_steps_submissions_and_retains_errors() {
    openapp_test_worker::on_main(|| {
        let value = Signal::new(5_f64);
        let field = number_field(value.clone())
            .input_policy(millimetres())
            .max(20.)
            .step(2.);
        let submitted = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let received = submitted.clone();
        let _subscription = field
            .submitted()
            .subscribe(move |v| received.borrow_mut().push(*v));
        field.set_text_for_test("30 mm".into());
        field.commit_text_for_test();
        SignalRuntime::flush();
        assert_eq!(value.peek(), 20.);
        assert_eq!(field.text_signal_for_test().peek(), "20 mm");
        assert_eq!(&*submitted.borrow(), &[Some(20.)]);
        field.set_text_for_test("mistake".into());
        field.commit_text_for_test();
        SignalRuntime::flush();
        assert_eq!(value.peek(), 20.);
        assert_eq!(field.text_signal_for_test().peek(), "mistake");
        assert_eq!(
            field.input_error_signal().peek().as_deref(),
            Some("Expected a value in mm")
        );
        assert_eq!(submitted.borrow().len(), 1);
        field.set_text_for_test("8 mm".into());
        field.commit_text_for_test();
        field.apply_step_up();
        assert_eq!(value.peek(), 10.);
        assert_eq!(field.input_error_signal().peek(), None);
    });
}

#[test]
fn custom_parser_cannot_inject_nonfinite_values_and_default_reverts() {
    let invalid = NumberInputPolicy::new(|_, _| Ok(f64::NAN), |_, _, _, _| "NaN".into());
    assert!(invalid.parse("anything", &Locale::EN_US).is_err());
    openapp_test_worker::on_main(|| {
        let value = Signal::new(3_f64);
        let field = number_field(value.clone());
        field.set_text_for_test("9".into());
        field.commit_text_for_test();
        field.set_text_for_test("bad".into());
        field.commit_text_for_test();
        assert_eq!(value.peek(), 9.);
        assert_eq!(field.text_signal_for_test().peek(), "9");
    });
}

#[test]
fn named_asset_uses_existing_decoder_and_development_source() {
    let asset = openapp_paint::AppAsset::new("brand.logo", b"invalid svg", None);
    assert!(asset
        .icon()
        .err()
        .unwrap()
        .to_string()
        .contains("brand.logo"));
    assert!(matches!(
        asset.image_source(),
        openapp_paint::ImageSource::Bytes(_)
    ));
    // The development source is the file while it exists on this machine.
    let dev = openapp_paint::AppAsset::new(
        "brand.logo",
        b"bytes",
        Some(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")),
    );
    assert!(matches!(
        dev.image_source(),
        openapp_paint::ImageSource::Path(_)
    ));
    // Elsewhere (a debug build run away from its source tree) it is the bytes.
    let moved = openapp_paint::AppAsset::new("brand.logo", b"bytes", Some("logo.svg"));
    assert!(matches!(
        moved.image_source(),
        openapp_paint::ImageSource::Bytes(_)
    ));
}

#[test]
fn announcement_uses_live_region_without_keyboard_focus() {
    use openapp_widget::Widget;
    openapp_test_worker::on_main(|| {
        let message = Signal::new(String::new());
        let region = openapp_widgets::announcement(message.clone());
        assert!(!region.is_focusable());
        message.set("Moved to position three".into());
        let node = region.accessibility().unwrap();
        assert_eq!(node.name.as_deref(), Some("Moved to position three"));
        assert!(matches!(
            node.state.live_region,
            Some(openapp_a11y::AxLiveRegion::Polite)
        ));
    });
}

#[test]
fn unit_policy_uses_locale_and_accepts_bare_canonical_numbers() {
    let policy = NumberInputPolicy::<f64>::unit("mm");
    assert_eq!(policy.parse("12 mm", &Locale::EN_US).unwrap(), 12.);
    assert_eq!(policy.parse("12", &Locale::EN_US).unwrap(), 12.);
    assert!(policy.parse("12 kg", &Locale::EN_US).is_err());
    assert_eq!(policy.parse("12,5 mm", &Locale::FR).unwrap(), 12.5);
    assert_eq!(policy.format(12.5, &Locale::FR, None, false), "12,5 mm");
}

#[test]
fn rejected_session_write_never_submits_a_value_it_did_not_apply() {
    openapp_test_worker::on_main(|| {
        let value = Signal::new(5_i32);
        let edit = openapp_signals::EditSession::new(value.clone());
        let field = number_field(edit.clone());
        let events = std::rc::Rc::new(std::cell::Cell::new(0));
        let received = events.clone();
        let _subscription = field
            .submitted()
            .subscribe(move |_| received.set(received.get() + 1));
        value.set(20);
        field.set_text_for_test("7".into());
        field.commit_text_for_test();
        SignalRuntime::flush();
        assert_eq!(value.peek(), 20);
        assert_eq!(events.get(), 0);
        assert_eq!(
            edit.error_signal().peek(),
            Some(openapp_signals::EditSessionError::Conflict)
        );
        assert!(field.input_error_signal().peek().is_some());
    });
}

#[test]
fn leaving_an_untouched_mixed_field_is_not_an_invalid_number() {
    openapp_test_worker::on_main(|| {
        let rows = Signal::new(vec![(1, 10_f64), (2, 20.)]);
        let selected = Signal::new(vec![1, 2]);
        let property = openapp_signals::AggregateBinding::new(
            rows.clone(),
            selected.read_only(),
            |r| r.0,
            |r| r.1,
            |r, v| r.1 = v,
        );
        let edit = property.begin_edit();
        let field = number_field(edit.clone())
            .input_policy(NumberInputPolicy::unit("mm").retain_invalid(true));
        field.commit_text_for_test();
        assert_eq!(field.input_error_signal().peek(), None);
        assert_eq!(rows.peek(), vec![(1, 10.), (2, 20.)]);
        assert!(edit.accept().unwrap().is_none());
    });
}

#[test]
fn custom_policy_participates_in_form_preparation_and_cancellation() {
    openapp_test_worker::on_main(|| {
        use openapp_widgets::EditorPreparationError;
        let value = Signal::new(5_f64);
        let field = number_field(value.clone()).input_policy(millimetres());
        let preparation = field.preparation();
        for spelling in ["bad", ""] {
            field.set_text_for_test(spelling.into());
            assert_eq!(preparation.prepare(), Err(EditorPreparationError::Invalid));
            assert_eq!(value.peek(), 5.);
            assert!(field.input_error_signal().peek().is_some());
            preparation.cancel();
            assert_eq!(field.input_error_signal().peek(), None);
            assert_eq!(field.text_signal_for_test().peek(), "5 mm");
        }
        field.set_text_for_test("12 mm".into());
        assert_eq!(preparation.prepare(), Ok(()));
        assert_eq!(value.peek(), 12.);
        let refused = openapp_signals::SignalBinding::with_writer(value.read_only(), |_| false);
        let field = number_field(refused).input_policy(millimetres());
        field.set_text_for_test("20 mm".into());
        assert_eq!(
            field.preparation().prepare(),
            Err(EditorPreparationError::Invalid)
        );
        assert_eq!(value.peek(), 12.);
    });
}
