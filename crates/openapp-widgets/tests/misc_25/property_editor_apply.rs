//! The typed property editor's Apply button and `Property::accept_value`.
//!
//! The button stages like `Property::apply`: an untouched draft writes
//! nothing, on a `Mixed` property too, and a refusal moves focus to the
//! editor. `accept_value` stays the explicit door for the shown seed, and it
//! names an unavailable source the way `apply` does.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{Property, PropertyErrorKind, PropertyValueState};
use openapp_widgets_testkit::MountSpec;

/// One number shared by every target: `Value` when they agree, `Mixed` when
/// they differ, `Unavailable` when nothing is selected.
fn shared(targets: &Signal<Vec<i64>>) -> Property<i64> {
    let (read, write) = (targets.clone(), targets.clone());
    Property::new(
        "width",
        "Width",
        0,
        move || {
            let all = read.get();
            match all.split_first() {
                Some((first, rest)) if rest.iter().all(|v| v == first) => {
                    PropertyValueState::Value(*first)
                }
                Some(_) => PropertyValueState::Mixed,
                None => PropertyValueState::Unavailable("Nothing selected".into()),
            }
        },
        move |_, next| {
            write.update(|all| all.iter_mut().for_each(|v| *v = next));
            Ok(())
        },
    )
}

fn mount(property: &Property<i64>) -> openapp_platform::headless::HeadlessHarness<WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    let editor = property.clone();
    let app = WidgetApp::new_once(move || WidgetApp::root(editor.number()));
    let mut h = MountSpec::new(Size {
        width: 420.0,
        height: 320.0,
    })
    .install(app);
    h.env().set_reduce_motion(true);
    h.tick_until_idle();
    h
}

#[test]
fn the_apply_button_writes_nothing_for_an_untouched_mixed_property() {
    on_main(|| {
        let targets = Signal::new(vec![1_i64, 2]);
        let property = shared(&targets);
        let mut h = mount(&property);
        assert_eq!(property.current(), PropertyValueState::Mixed);
        h.ax_press("Apply").unwrap();
        h.tick_until_idle();
        assert_eq!(
            targets.peek(),
            vec![1, 2],
            "Apply on an untouched Mixed editor must not write the seed"
        );
        assert_eq!(property.error_signal().peek(), None);
        // The explicit door still gives every target the shown seed.
        property.accept_value().unwrap();
        assert_eq!(targets.peek(), vec![0, 0]);
    });
}

#[test]
fn the_apply_button_writes_a_touched_mixed_draft_to_every_target() {
    on_main(|| {
        let targets = Signal::new(vec![1_i64, 2]);
        let property = shared(&targets);
        let mut h = mount(&property);
        property.set_draft(7);
        h.tick_until_idle();
        h.ax_press("Apply").unwrap();
        h.tick_until_idle();
        assert_eq!(targets.peek(), vec![7, 7]);
    });
}

#[test]
fn a_refusal_from_the_apply_button_focuses_the_editor() {
    on_main(|| {
        let targets = Signal::new(vec![3_i64, 3]);
        let property = shared(&targets);
        let mut h = mount(&property);
        // A dirty draft survives the source moving underneath it, so Apply
        // must refuse the stale edit.
        property.set_draft(9);
        h.tick_until_idle();
        targets.set(vec![4, 4]);
        h.tick_until_idle();
        let before = h.focused_widget();
        h.ax_press("Apply").unwrap();
        h.tick_until_idle();
        assert_eq!(targets.peek(), vec![4, 4]);
        assert_eq!(
            property.error_signal().peek().map(|e| e.kind()),
            Some(PropertyErrorKind::Stale)
        );
        let focused = h
            .focused_widget()
            .expect("a refused Apply moves focus to the editor");
        assert_ne!(Some(focused), before);
        let runtime = h.app().runtime(WindowId::MAIN).expect("main window");
        let editor = runtime
            .arena()
            .get(focused)
            .map(|widget| widget.type_name().to_owned());
        // The number editor's own input, not the Apply button it came from.
        assert_eq!(editor.as_deref(), Some("TextField"));
    });
}

#[test]
fn accept_value_names_an_unavailable_source_like_apply() {
    on_main(|| {
        let targets = Signal::new(Vec::<i64>::new());
        let property = shared(&targets);
        property.set_draft(5);
        let applied = property.apply().unwrap_err();
        let accepted = property.accept_value().unwrap_err();
        assert_eq!(applied.kind(), PropertyErrorKind::Unavailable);
        assert_eq!(accepted.kind(), PropertyErrorKind::Unavailable);
        assert_eq!(accepted.message(), applied.message());
        // A source that moved since the session loaded is still `Stale`.
        let targets = Signal::new(vec![1_i64, 1]);
        let property = shared(&targets);
        property.set_draft(5);
        targets.set(vec![2, 2]);
        assert_eq!(
            property.accept_value().unwrap_err().kind(),
            PropertyErrorKind::Stale
        );
    });
}
