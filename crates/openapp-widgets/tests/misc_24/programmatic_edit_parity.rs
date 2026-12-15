use openapp_platform::{input_recipe, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_text::{CaretPos, EditHistory, GapBuffer, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::*;

#[test]
fn programmatic_replace_and_set_text_preserve_undo_redo_caret_on_all_editors() {
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        macro_rules! check {
            ($builder:expr) => {{
                for whole in [false, true] {
                    let mut rt = Runtime::new(WindowId::MAIN);
                    let builder = rt.scope_run(|| $builder);
                    let handle = builder.handle();
                    let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                    rt.set_root(id);
                    rt.focus_mut()
                        .focus(WidgetHandle::<dyn Widget>::from_id(id));
                    let caret = handle.caret().unwrap();
                    caret.set_position(CaretPos(3));
                    if whole {
                        handle.set_text("Q🙂");
                    } else {
                        handle.replace(1..3, "x").unwrap();
                    }
                    let edited = if whole { "Q🙂" } else { "Ax🙂Z" };
                    assert_eq!(handle.text().with(str::to_owned), edited);
                    for redo in [false, true] {
                        rt.dispatch_event(
                            &input_recipe::KeyDown {
                                key: Key::Character("z".into()),
                                modifiers: Modifiers::ACCELERATOR
                                    | Modifiers::accelerator_concrete(
                                        openapp_geo::Platform::current(),
                                    )
                                    | if redo {
                                        Modifiers::SHIFT
                                    } else {
                                        Modifiers::NONE
                                    },
                                repeat: false,
                            }
                            .build(),
                        );
                        assert_eq!(
                            handle.text().with(str::to_owned),
                            if redo { edited } else { "Aé🙂Z" }
                        );
                        assert_eq!(caret.peek_position(), CaretPos(if redo { 2 } else { 3 }));
                    }
                }
            }};
        }
        check!(text_field(EditHistory::new(GapBuffer::from("Aé🙂Z"))));
        check!(text_area(EditHistory::new(GapBuffer::from("Aé🙂Z"))));
        check!(rich_text_field(StyledString::with_text(
            "Aé🙂Z",
            RichStyle::plain()
        )));
        check!(rich_text_area(StyledString::with_text(
            "Aé🙂Z",
            RichStyle::plain()
        )));
    });
}

#[test]
fn programmatic_edits_cancel_composition_validate_bytes_and_bypass_input_limits() {
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        macro_rules! check {
            ($builder:expr) => {{
                for whole in [false, true] {
                    let mut rt = Runtime::new(WindowId::MAIN);
                    let read_only = rt.scope_run(|| Signal::new(false));
                    let disabled = rt.scope_run(|| Signal::new(false));
                    let builder = rt.scope_run(|| {
                        $builder
                            .read_only(read_only.clone())
                            .disabled(disabled.clone())
                            .max_length(1)
                    });
                    let handle = builder.handle();
                    let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                    rt.set_root(id);
                    rt.focus_mut()
                        .focus(WidgetHandle::<dyn Widget>::from_id(id));
                    let caret = handle.caret().unwrap();
                    caret.set_selection(CaretPos(0)..CaretPos(4));
                    rt.dispatch_event(&UiEvent::ImeComposition {
                        preedit: "x".into(),
                        cursor: None,
                    });
                    assert!(handle.composition_range().is_some());
                    // Range coordinates belong to the restored committed text.
                    assert!(handle.replace(2..3, "invalid").is_err());
                    assert_eq!(handle.text().with(str::to_owned), "Aé🙂Z");
                    assert!(handle.composition_range().is_none());
                    caret.set_selection(CaretPos(0)..CaretPos(4));
                    rt.dispatch_event(&UiEvent::ImeComposition {
                        preedit: "x".into(),
                        cursor: None,
                    });
                    read_only.set(true);
                    disabled.set(true);
                    if whole {
                        handle.set_text("all\n🙂");
                    } else {
                        handle.replace(1..3, "long\n🙂").unwrap();
                    }
                    assert_eq!(
                        handle.text().with(str::to_owned),
                        if whole {
                            "all\n🙂"
                        } else {
                            "Along\n🙂🙂Z"
                        }
                    );
                    assert!(handle.composition_range().is_none());
                }
            }};
        }
        check!(text_field(EditHistory::new(GapBuffer::from("Aé🙂Z"))));
        check!(text_area(EditHistory::new(GapBuffer::from("Aé🙂Z"))));
        check!(rich_text_field(StyledString::with_text(
            "Aé🙂Z",
            RichStyle::plain()
        )));
        check!(rich_text_area(StyledString::with_text(
            "Aé🙂Z",
            RichStyle::plain()
        )));
    });
}

#[test]
fn spellcheck_cannot_turn_bound_value_sync_into_an_edit_subscription() {
    use openapp_geo::Locale;
    use openapp_signals::SignalRuntime;
    use openapp_text::{SpellCheckProvider, WordVerdict};
    struct Accept;
    impl SpellCheckProvider for Accept {
        fn check_word(&self, _: &str, _: &Locale) -> WordVerdict {
            WordVerdict::Correct
        }
        fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
            vec![]
        }
        fn supports_locale(&self, _: &Locale) -> bool {
            true
        }
    }
    openapp_test_worker::on_main(|| {
        macro_rules! check {
            ($builder:path) => {{
                let value = Signal::new("initial".to_string());
                let builder = $builder(value.clone());
                let handle = builder.handle();
                let editor = builder.build();
                editor.install_spell_provider(Accept);
                value.set("external".to_string());
                SignalRuntime::flush();
                assert_eq!(handle.text(), "external");
                assert!(editor.append_for_test("!"));
                SignalRuntime::flush();
                assert_eq!(value.peek(), "external!");
                assert_eq!(handle.text(), "external!");
            }};
        }
        check!(text_field_bound);
        check!(text_area_bound);
        check!(rich_text_field_bound);
        check!(rich_text_area_bound);
    });
}
