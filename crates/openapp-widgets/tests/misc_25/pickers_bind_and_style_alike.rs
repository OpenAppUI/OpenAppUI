//! The picker family binds its value one way and offers the same form
//! controls: every value picker takes `impl Into<SignalBinding<..>>` (a
//! `Signal` or a projection of one), the font picker included; and a
//! `DateTimePicker` can be
//! disabled and styled like the `DatePicker` and `TimePicker` it hosts, with
//! `ColorPicker` and `CalendarView` styleable like `ColorWell`.

use crate::public_baseline::{declarations, lines};

#[test]
fn every_picker_constructor_takes_a_signal_binding() {
    let mut failures = Vec::new();
    for item in [
        "openapp::date_picker",
        "openapp::time_picker",
        "openapp::calendar_view",
        "openapp::date_time_picker",
        "openapp::DateTimePicker::new",
        "openapp::color_picker",
        "openapp::ColorPicker::new",
        "openapp::color_well",
        "openapp::ColorWell::new",
        "openapp::font_picker",
        "openapp::FontPicker::new",
    ] {
        let found = declarations(item);
        let functions: Vec<_> = found.iter().filter(|line| line.contains(": fn")).collect();
        if functions.is_empty() {
            failures.push(format!("{item}: not in the baseline"));
        }
        for line in functions {
            if !line.contains("impl convert::Into<openapp::SignalBinding<") {
                failures.push(format!("{item} does not take a SignalBinding: {line}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "picker bindings differ:\n{}",
        failures.join("\n")
    );
}

#[test]
fn the_date_time_picker_disables_and_every_picker_is_styleable() {
    let lines = lines();
    let mut failures = Vec::new();
    let disabled = declarations("openapp::DateTimePicker::disabled");
    if !disabled
        .iter()
        .any(|line| line.contains("disabled: impl convert::Into<openapp::MaybeSignal<bool>>"))
    {
        failures.push(format!(
            "DateTimePicker has no `disabled(impl Into<MaybeSignal<bool>>)`: {disabled:?}"
        ));
    }
    for ty in [
        "DatePicker",
        "TimePicker",
        "DateTimePicker",
        "ColorWell",
        "ColorPicker",
        "CalendarView",
        "FontPicker",
    ] {
        let want = format!("openapp::{ty}: impl openapp::Styleable for openapp::{ty}");
        if !lines.contains(&want) {
            failures.push(format!("{ty} is not Styleable"));
        }
    }
    assert!(
        failures.is_empty(),
        "picker form controls differ:\n{}",
        failures.join("\n")
    );
}

/// A disabled `DateTimePicker` disables both hosted halves: the runtime gives
/// every node of the mounted picker the DISABLED bit (focus, input, the
/// accessibility tree and paint all read it), and an enabled one gives none.
#[test]
fn a_disabled_date_time_picker_disables_both_halves() {
    use openapp_widget::{pseudo, Widget};
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        for disabled in [true, false] {
            let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
            rt.subscribe_theme(openapp_signals::Signal::new(openapp_style::Theme::light()));
            let value = openapp_signals::Signal::new(openapp_widgets::DateTime::new(
                openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
                openapp_widgets::Time::from_hms(10, 30, 0),
            ));
            let root = rt.scope_run(move || -> Box<dyn Widget> {
                Box::new(openapp_widgets::date_time_picker(value).disabled(disabled))
            });
            let (id, _) = rt.insert_dyn_scoped(root);
            rt.set_root(id);
            rt.layout(openapp_geo::Size {
                width: 420.0,
                height: 80.0,
            });
            let nodes: Vec<_> = std::iter::once(id).chain(rt.descendants(id)).collect();
            assert!(nodes.len() >= 3, "the picker mounts its two halves");
            for node in nodes {
                let bit = rt.arena().pseudo_state_bits(node) & pseudo::DISABLED != 0;
                assert_eq!(
                    bit,
                    disabled,
                    "`{}` under a DateTimePicker with disabled({disabled})",
                    rt.arena().get(node).map_or("?", |w| w.type_name())
                );
            }
        }
    });
}
