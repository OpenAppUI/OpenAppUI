//! Real dispatch checks for completion keys and declarative editor focus transfer.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::{query::Query, Key, Modifiers};
use openapp_signals::{MaybeSignal, Signal};
use openapp_widget::{Accessible, Sizable, SubmitFocus, WidgetApp};
use openapp_widgets::{button, column, text_field_bound, KeyClaim};
use std::{cell::RefCell, rc::Rc};

#[test]
fn reactive_claimed_tab_is_consumed_and_unclaimed_tab_cycles_focus() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("source".to_string());
        let claim = Signal::new(KeyClaim::Only(vec![Key::Tab, Key::ArrowDown]));
        let count = Signal::new(0usize);
        let observed = count.clone();
        let input = value.clone();
        let keys = claim.clone();
        let app = WidgetApp::new(move || {
            let field = text_field_bound(input.clone())
                .accessibility_label("Input")
                .keys(keys.clone());
            let n = observed.clone();
            field.key_claimed().listen(move |_| n.update(|n| *n += 1));
            WidgetApp::root(
                column().child(field.build().width(240.0)).child(
                    text_field_bound(Signal::new("next".to_string()))
                        .accessibility_label("Next")
                        .build()
                        .width(240.0),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let hit = h
            .find(Query::role(AxRole::TextField, Some("Input")))
            .unique_ax()
            .unwrap();
        h.click_hit(&hit);
        h.tick_until_idle();
        h.press_key(Key::Tab);
        h.tick_until_idle();
        assert_eq!(count.peek(), 1);
        h.type_str("!");
        h.tick_until_idle();
        assert!(value.peek().contains('!'));
        claim.set(KeyClaim::Observe);
        h.tick_until_idle();
        h.press_key(Key::Tab);
        h.tick_until_idle();
        h.type_str("other");
        h.tick_until_idle();
        assert_eq!(count.peek(), 1);
        assert!(!value.peek().contains("other"));
    });
}
#[test]
fn key_claims_preserve_modifier_shortcuts_and_active_ime() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("seed".to_string());
        let events = Signal::new(0usize);
        let holder = Rc::new(RefCell::new(None));
        let current = holder.clone();
        let input = value.clone();
        let count = events.clone();
        let app = WidgetApp::new(move || {
            let field = text_field_bound(input.clone())
                .accessibility_label("Input")
                .keys(KeyClaim::All);
            *current.borrow_mut() = Some(field.handle());
            let count = count.clone();
            field
                .key_claimed()
                .listen(move |_| count.update(|n| *n += 1));
            WidgetApp::root(field.build().width(240.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let hit = h
            .find(Query::role(AxRole::TextField, Some("Input")))
            .unique_ax()
            .unwrap();
        h.click_hit(&hit);
        h.tick_until_idle();
        h.chord(
            Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            Key::Character("a".into()),
        );
        h.type_str("漢");
        h.tick_until_idle();
        assert_eq!(value.peek(), "漢");
        assert_eq!(events.peek(), 0);
        h.compose("字", Some((3, 3)));
        h.tick_until_idle();
        assert!(
            holder
                .borrow()
                .as_ref()
                .unwrap()
                .composition_range()
                .is_some(),
            "preedit must stay active"
        );
        // A function key does not finalize native composition; completion must
        // leave it untouched. Navigation keys that the IME delivers to the app
        // intentionally finalize composition in the runtime before dispatch.
        h.press_key(Key::F4);
        h.tick_until_idle();
        assert_eq!(events.peek(), 0);
        assert!(holder
            .borrow()
            .as_ref()
            .unwrap()
            .composition_range()
            .is_some());
        h.commit("字");
        h.tick_until_idle();
        assert_eq!(value.peek(), "漢字");
        h.press_key(Key::ArrowDown);
        h.tick_until_idle();
        assert_eq!(events.peek(), 1);
    });
}
#[test]
fn local_button_activation_returns_typing_focus_to_the_mounted_editor() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("".to_string());
        let input = value.clone();
        let app = WidgetApp::new(move || {
            let field = text_field_bound(input.clone()).accessibility_label("Input");
            let identity = field.handle().widget_id_signal();
            WidgetApp::root(column().child(field.build().width(240.0)).child(
                button("Return to input").activation_focus(MaybeSignal::computed(move || {
                    identity.get().map_or(SubmitFocus::Keep, SubmitFocus::To)
                })),
            ))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let hit = h
            .find(Query::role(AxRole::Button, Some("Return to input")))
            .unique_ax()
            .unwrap();
        h.click_hit(&hit);
        h.tick_until_idle();
        h.type_str("returned");
        h.tick_until_idle();
        assert_eq!(value.peek(), "returned");
    });
}

#[test]
fn explicit_editor_chords_preserve_plain_enter_modifiers_and_native_newlines() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let claimed = Signal::new(0usize);
        let submitted = Signal::new(0usize);
        let source = Signal::new("source".to_string());
        let claim =
            KeyClaim::Only(vec![Key::F4]).with_shortcuts(vec![openapp_platform::Shortcut::new(
                Modifiers::CTRL,
                Key::Enter,
            )]);
        assert!(!claim.claims(&Key::Enter, &Modifiers::NONE));
        assert!(claim.claims(&Key::F4, &Modifiers::NONE));
        assert!(
            !claim.claims(&Key::F4, &Modifiers::ALT),
            "a plain claim leaves its chord alone"
        );
        assert!(claim.claims(&Key::Enter, &Modifiers::CTRL));
        assert!(!claim.claims(&Key::Enter, &(Modifiers::CTRL | Modifiers::SHIFT)));
        let c = claimed.clone();
        let submit = submitted.clone();
        let input = source.clone();
        let app = WidgetApp::new(move || {
            let field = text_field_bound(Signal::new("field".into()))
                .accessibility_label("Field")
                .keys(claim.clone())
                .submit_key(openapp_widget::SubmitKey::Enter);
            let count = c.clone();
            field
                .key_claimed()
                .listen(move |_| count.update(|n| *n += 1));
            let count = submit.clone();
            field.submitted().listen(move |_| count.update(|n| *n += 1));
            let area = openapp_widgets::text_area_bound(input.clone())
                .accessibility_label("Area")
                .keys(claim.clone())
                .alt_enter_newline(true)
                .submit_key(openapp_widget::SubmitKey::Enter);
            let count = c.clone();
            area.key_claimed()
                .listen(move |_| count.update(|n| *n += 1));
            let count = submit.clone();
            area.submitted().listen(move |_| count.update(|n| *n += 1));
            WidgetApp::root(
                column()
                    .child(field.build().width(240.0))
                    .child(area.build().width(240.0).height(100.0)),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        for (role, name) in [
            (AxRole::TextField, "Field"),
            (AxRole::MultilineTextField, "Area"),
        ] {
            h.click_hit(&h.find(Query::role(role, Some(name))).unique_ax().unwrap());
            h.tick_until_idle();
            let before = submitted.peek();
            let count = claimed.peek();
            h.chord(Modifiers::CTRL, Key::Enter);
            h.tick_until_idle();
            assert_eq!(claimed.peek(), count + 1);
            assert_eq!(submitted.peek(), before);
            h.press_key(Key::Enter);
            h.tick_until_idle();
            assert_eq!(submitted.peek(), before + 1);
            h.press_key(Key::F4);
            h.tick_until_idle();
            assert_eq!(claimed.peek(), count + 2);
        }
        h.chord(Modifiers::ALT, Key::Enter);
        h.tick_until_idle();
        assert!(source.peek().contains('\n'));
        assert_eq!(claimed.peek(), 4);
    });
}

#[test]
fn identity_only_observer_clears_on_editor_replacement_and_routes_live_focus() {
    on_main(|| {
        use openapp_geo::WidgetId;
        use openapp_signals::ReadSignal;
        use openapp_widget::{dynamic, Widget};
        use openapp_widgets::container;
        openapp_text::install_default_text_model_registry_factory();
        let shown = Signal::new(true);
        let observed: Rc<RefCell<Vec<ReadSignal<Option<WidgetId>>>>> =
            Rc::new(RefCell::new(Vec::new()));
        let captured = observed.clone();
        let visible = shown.clone();
        let app =
            WidgetApp::new(move || {
                let read = visible.clone();
                let render = captured.clone();
                let target = captured.clone();
                WidgetApp::root(
                    column()
                        .child(dynamic(read, (), move |visible, _| -> Box<dyn Widget> {
                            if !visible {
                                return Box::new(container());
                            }
                            let field = text_field_bound(Signal::new(String::new()))
                                .accessibility_label("Observed input");
                            let id = field.handle().widget_id_signal();
                            assert!(id.peek().is_none());
                            render.borrow_mut().push(id);
                            Box::new(field.build())
                        }))
                        .child(button("Focus observed input").activation_focus(
                            MaybeSignal::computed(move || {
                                target
                                    .borrow()
                                    .last()
                                    // PEEK-IN-SCOPE-OK: the focus target is read once at activation time, not tracked; this derived source is a submit-time policy, not a memo.
                                    .and_then(|id| id.peek())
                                    .map_or(SubmitFocus::Keep, SubmitFocus::To)
                            }),
                        )),
                )
            });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.,
            height: 400.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let first = observed.borrow()[0].clone();
        let first_id = first.peek().unwrap();
        assert_eq!(
            Some(first_id),
            h.find(Query::role(AxRole::TextField, Some("Observed input")))
                .unique_ax()
                .unwrap()
                .widget_id()
        );
        h.click_hit(
            &h.find(Query::role(AxRole::Button, Some("Focus observed input")))
                .unique_ax()
                .unwrap(),
        );
        h.tick_until_idle();
        assert_eq!(h.focused_widget(), Some(first_id));
        shown.set(false);
        h.tick_until_idle();
        assert!(h
            .find(Query::role(AxRole::TextField, Some("Observed input")))
            .unique_ax()
            .is_none());
        h.click_hit(
            &h.find(Query::role(AxRole::Button, Some("Focus observed input")))
                .unique_ax()
                .unwrap(),
        );
        h.tick_until_idle();
        assert_ne!(h.focused_widget(), Some(first_id));
        // Dynamic replacement removes the visible edge immediately; physical
        // severance is the documented next-frame drain. Observe that actual
        // boundary, rather than equating absence from AX with severance.
        let window = h.window_id();
        let runtime = h.app_mut().runtime_mut(window).unwrap();
        if runtime.arena().get(first_id).is_some() {
            assert_ne!(
                runtime.arena().visibility(first_id),
                openapp_widget::Visibility::Shown
            );
        }
        runtime.drain_drop_queue_for_test_support();
        assert!(runtime.arena().get(first_id).is_none());
        assert!(first.peek().is_none());
        shown.set(true);
        h.tick_until_idle();
        let replacement = observed.borrow().last().unwrap().peek().unwrap();
        assert_ne!(replacement, first_id);
        h.click_hit(
            &h.find(Query::role(AxRole::Button, Some("Focus observed input")))
                .unique_ax()
                .unwrap(),
        );
        h.tick_until_idle();
        assert_eq!(h.focused_widget(), Some(replacement));
        assert!(first.peek().is_none());
    });
}
