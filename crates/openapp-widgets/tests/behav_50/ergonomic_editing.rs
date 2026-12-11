//! Editing through real NumberField keyboard/focus dispatch.
use openapp_geo::{Platform, Size};
use openapp_platform::{Key, Modifiers};
use openapp_signals::{AggregateBinding, EditSession, Signal};
use openapp_widget::{Accessible, Sizable, WidgetApp};
use openapp_widgets::{button, column, number_field, NumberInputPolicy};
use openapp_widgets_testkit::{harness_input::clear_focused_text, on_main, MountSpec};
use std::{cell::RefCell, rc::Rc};

#[test]
fn slider_previews_a_projected_session_and_cancel_preserves_siblings() {
    on_main(|| {
        let state = Signal::new((50_f32, 7_i32));
        let edit = EditSession::new(state.project(|v| v.0, |v, n| v.0 = n));
        let slider = openapp_widgets::slider(edit.binding())
            .range(0., 100.)
            .step(1.)
            .disabled(edit.finished_signal());
        let app = WidgetApp::new_once(|| WidgetApp::root(slider));
        let mut h = MountSpec::new(Size {
            width: 300.,
            height: 100.,
        })
        .unpainted()
        .install(app);
        h.tick();
        h.press_key(Key::Tab);
        h.press_key(Key::ArrowRight);
        h.tick();
        assert_eq!(state.peek().0, 51.);
        state.update(|v| v.1 = 9);
        edit.cancel().unwrap();
        h.tick();
        assert_eq!(state.peek(), (50., 9));
        h.press_key(Key::ArrowRight);
        h.tick();
        assert_eq!(state.peek(), (50., 9));
    });
}

#[test]
fn mixed_inspector_previews_accepts_and_undoes_through_real_controls() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let objects = Signal::new(vec![(1, 10., true), (2, 20., false), (3, 30., true)]);
        let selected = Signal::new(vec![1, 2]);
        let property = AggregateBinding::new(
            objects.clone(),
            selected.read_only(),
            |o| o.0,
            |o| o.1,
            |o, width| o.1 = width,
        );
        let edit = property.begin_edit();
        let field = number_field(edit.clone())
            .input_policy(NumberInputPolicy::unit("mm"))
            .accessibility_label("Width")
            .width(180.);
        let text = field.text_signal_for_test();
        let history = Rc::new(RefCell::new(None));
        let apply = button("Apply");
        apply.clicked().listen({
            let edit = edit.clone();
            let history = history.clone();
            move |_| *history.borrow_mut() = edit.accept().unwrap()
        });
        let undo = button("Undo");
        undo.clicked().listen({
            let history = history.clone();
            move |_| history.borrow().as_ref().unwrap().undo().unwrap()
        });
        let app =
            WidgetApp::new_once(|| WidgetApp::root(column().child(field).child(apply).child(undo)));
        let mut h = MountSpec::new(Size {
            width: 300.,
            height: 200.,
        })
        .unpainted()
        .install(app);
        h.tick();
        assert_eq!(text.peek(), "");
        clear_focused_text(&mut h, Platform::current());
        h.type_str("15 mm");
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(objects.peek()[0].1, 15.);
        assert_eq!(objects.peek()[1].1, 15.);
        h.chord(
            Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(Platform::current()),
            Key::Character("a".into()),
        );
        h.type_str("25 mm");
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(objects.peek()[0].1, 25.);
        objects.update(|rows| rows[0].2 = false);
        selected.set(vec![3]);
        h.click_label("Apply");
        h.tick();
        assert!(edit.finished_signal().peek());
        h.click_label("Undo");
        h.tick();
        assert_eq!(
            objects.peek(),
            vec![(1, 10., false), (2, 20., false), (3, 30., true)]
        );
        history.borrow().as_ref().unwrap().redo().unwrap();
        assert_eq!(
            objects.peek(),
            vec![(1, 25., false), (2, 25., false), (3, 30., true)]
        );
    });
}

#[test]
fn retained_invalid_unit_draft_survives_blur_and_refocus() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Signal::new((9.0_f64, 1_i32));
        let value = model.project(|model| model.0, |model, value| model.0 = value);
        let edit = EditSession::new(value.clone());
        let field = number_field(edit.clone())
            .input_policy(NumberInputPolicy::unit("mm").retain_invalid(true))
            .accessibility_label("Length")
            .width(180.);
        let text = field.text_signal_for_test();
        let error = field.input_error_signal();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(column().child(field).child(button("Elsewhere")))
        });
        let mut h = MountSpec::new(Size {
            width: 300.,
            height: 200.,
        })
        .unpainted()
        .install(app);
        h.tick();
        clear_focused_text(&mut h, Platform::current());
        h.type_str("bad units");
        assert_eq!(text.peek(), "bad units");
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(value.peek(), 9.);
        assert!(error.peek().is_some());
        h.click_label("Elsewhere");
        h.tick();
        assert_eq!(text.peek(), "bad units");
        h.click_label("Length");
        h.tick();
        assert_eq!(text.peek(), "bad units");
        model.update(|model| model.1 = 2);
        h.tick();
        assert_eq!(
            text.peek(),
            "bad units",
            "sibling writes preserve the draft"
        );
        assert!(error.peek().is_some());
        value.set_if_changed(42.);
        h.tick();
        h.tick();
        assert_eq!(text.peek(), "42 mm");
        assert_eq!(error.peek(), None);
        assert_eq!(
            edit.cancel(),
            Err(openapp_signals::EditSessionError::Conflict)
        );
        assert_eq!(value.peek(), 42.);
    });
}

#[test]
fn empty_selection_is_disabled_and_reacts_when_objects_are_selected() {
    on_main(|| {
        use openapp_widget::Widget;
        openapp_text::install_default_text_model_registry_factory();
        let objects = Signal::new(vec![(1, 10_i32)]);
        let selected = Signal::new(Vec::<i32>::new());
        let property = AggregateBinding::new(
            objects.clone(),
            selected.read_only(),
            |o| o.0,
            |o| o.1,
            |o, v| o.1 = v,
        );
        let field = number_field(property)
            .disabled(false)
            .accessibility_label("Count");
        assert!(field.accessibility().unwrap().state.disabled);
        field.set_text_for_test("77".into());
        field.commit_text_for_test();
        assert_eq!(objects.peek(), vec![(1, 10)]);
        let text = field.text_signal_for_test();
        let app = WidgetApp::new_once(|| WidgetApp::root(field));
        let mut h = MountSpec::new(Size {
            width: 300.,
            height: 100.,
        })
        .unpainted()
        .install(app);
        selected.set(vec![1]);
        h.tick();
        h.tick();
        assert_eq!(text.peek(), "10");
        clear_focused_text(&mut h, Platform::current());
        h.type_str("12");
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(objects.peek(), vec![(1, 12)]);
    });
}
