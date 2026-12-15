use openapp_platform::{input_recipe, Key, Modifiers, WindowId};
use openapp_text::{CaretPos, EditHistory, GapBuffer, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::*;
macro_rules! check {
    ($name:ident, $builder:expr) => {
        #[test]
        fn $name() {
            openapp_test_worker::on_main(|| {
                openapp_text::install_default_text_model_registry_factory();
                let mut rt = Runtime::new(WindowId::MAIN);
                let builder = rt.scope_run(|| $builder);
                let handle = builder.handle();
                let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                rt.set_root(id);
                rt.focus_mut()
                    .focus(WidgetHandle::<dyn Widget>::from_id(id));
                let caret = handle.caret().unwrap();
                caret.set_selection(CaretPos(1)..CaretPos(3));
                rt.dispatch_event(
                    &input_recipe::KeyDown {
                        key: Key::Enter,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(
                    handle.text().with(str::to_owned),
                    "A\nZ",
                    "Enter must replace the active selection"
                );
                assert_eq!(caret.peek_position(), CaretPos(2));
            });
        }
    };
}
check!(
    plain_enter_replaces_selection,
    text_area(EditHistory::new(GapBuffer::from("Aé🙂Z")))
);
check!(
    rich_enter_replaces_selection,
    rich_text_area(StyledString::with_text("Aé🙂Z", RichStyle::plain()))
);
check!(
    plain_enter_at_cap_replaces_selection,
    text_area(EditHistory::new(GapBuffer::from("Aé🙂Z"))).max_length(4)
);
check!(
    rich_enter_at_cap_replaces_selection,
    rich_text_area(StyledString::with_text("Aé🙂Z", RichStyle::plain())).max_length(4)
);

fn accelerator() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}

#[test]
fn rich_enter_preserves_unicode_direction_caps_style_and_history() {
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for cap in [None, Some(4)] {
            for (anchor, active, expected, after) in
                [(1, 3, "A\nZ", 2), (3, 1, "A\nZ", 2), (2, 2, "Aé\n🙂Z", 3)]
            {
                let mut rt = Runtime::new(WindowId::MAIN);
                let builder = rt.scope_run(|| {
                    let builder = rich_text_area(StyledString::with_text(
                        "Aé🙂Z",
                        RichStyle::plain().with_bold(true),
                    ));
                    if let Some(cap) = cap {
                        builder.max_length(cap)
                    } else {
                        builder
                    }
                });
                let handle = builder.handle();
                let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                rt.set_root(id);
                rt.focus_mut()
                    .focus(WidgetHandle::<dyn Widget>::from_id(id));
                let caret = handle.caret().unwrap();
                caret.set_selection(CaretPos(anchor)..CaretPos(active));
                rt.dispatch_event(
                    &input_recipe::KeyDown {
                        key: Key::Enter,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                if cap.is_some() && anchor == active {
                    assert_eq!(handle.text().with(str::to_owned), "Aé🙂Z");
                    assert_eq!(caret.peek_position(), CaretPos(active));
                    continue;
                }
                assert_eq!(handle.text().with(str::to_owned), expected);
                assert_eq!(caret.peek_position(), CaretPos(after));
                assert!(
                    handle.style_at_for_test(expected.find('\n').unwrap()).bold,
                    "newline inherits the insertion run"
                );
                rt.dispatch_event(
                    &input_recipe::KeyDown {
                        key: Key::Character("z".into()),
                        modifiers: accelerator(),
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(handle.text().with(str::to_owned), "Aé🙂Z");
                assert_eq!(caret.peek_position(), CaretPos(active));
                rt.dispatch_event(
                    &input_recipe::KeyDown {
                        key: Key::Character("z".into()),
                        modifiers: accelerator() | Modifiers::SHIFT,
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(handle.text().with(str::to_owned), expected);
                assert_eq!(caret.peek_position(), CaretPos(after));
            }
        }
    });
}

#[test]
fn rich_enter_obeys_submit_read_only_and_disabled_policy() {
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_widget::SubmitKey;
    use std::{cell::Cell, rc::Rc};
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for submit in [SubmitKey::ShiftEnter, SubmitKey::Enter] {
            for readonly in [false, true] {
                for disabled in [false, true] {
                    let mut rt = Runtime::new(WindowId::MAIN);
                    let builder = rt.scope_run(|| {
                        rich_text_area(StyledString::with_text("Aé🙂Z", RichStyle::plain()))
                            .max_length(4)
                            .submit_key(submit)
                            .read_only(Signal::new(readonly))
                            .disabled(Signal::new(disabled))
                    });
                    let handle = builder.handle();
                    let count = Rc::new(Cell::new(0));
                    let called = count.clone();
                    let _subscription = handle
                        .submitted()
                        .subscribe(move |_| called.set(called.get() + 1));
                    let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                    rt.set_root(id);
                    rt.focus_mut()
                        .focus(WidgetHandle::<dyn Widget>::from_id(id));
                    let caret = handle.caret().unwrap();
                    caret.set_selection(CaretPos(1)..CaretPos(3));
                    let edit_modifiers = if submit == SubmitKey::Enter {
                        Modifiers::SHIFT
                    } else {
                        Modifiers::NONE
                    };
                    rt.dispatch_event(
                        &input_recipe::KeyDown {
                            key: Key::Enter,
                            modifiers: edit_modifiers,
                            repeat: false,
                        }
                        .build(),
                    );
                    SignalRuntime::flush();
                    assert_eq!(
                        handle.text().with(str::to_owned),
                        if readonly || disabled {
                            "Aé🙂Z"
                        } else {
                            "A\nZ"
                        }
                    );
                    assert_eq!(count.get(), 0);
                    rt.dispatch_event(
                        &input_recipe::KeyDown {
                            key: Key::Enter,
                            modifiers: if submit == SubmitKey::Enter {
                                Modifiers::NONE
                            } else {
                                Modifiers::SHIFT
                            },
                            repeat: false,
                        }
                        .build(),
                    );
                    SignalRuntime::flush();
                    assert_eq!(count.get(), usize::from(!readonly && !disabled));
                }
            }
        }
    });
}

#[test]
fn all_four_hosts_clamp_reversed_scalar_selection_and_coalesce_typing() {
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        macro_rules! check_host {
            ($builder:expr) => {{
                let mut rt = Runtime::new(WindowId::MAIN);
                let builder = rt.scope_run(|| $builder);
                let handle = builder.handle();
                let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                rt.set_root(id);
                rt.focus_mut()
                    .focus(WidgetHandle::<dyn Widget>::from_id(id));
                handle.select(std::ops::Range {
                    start: usize::MAX,
                    end: 1,
                });
                assert_eq!(handle.caret().unwrap().peek_position(), CaretPos(1));
                assert_eq!(handle.caret().unwrap().peek_selection(), Some(1..4));
                rt.dispatch_event(&input_recipe::TextInput { text: "x".into() }.build());
                rt.dispatch_event(&input_recipe::TextInput { text: "y".into() }.build());
                assert_eq!(handle.text().with(str::to_owned), "Axy");
                rt.dispatch_event(
                    &input_recipe::KeyDown {
                        key: Key::Character("z".into()),
                        modifiers: accelerator(),
                        repeat: false,
                    }
                    .build(),
                );
                // Replacing a selection starts a history transaction; following
                // typing remains one run and never creates per-character undo.
                assert!(matches!(
                    handle.text().with(str::to_owned).as_str(),
                    "Aé🙂Z" | "Ax"
                ));
                handle.set_text("abc");
                handle.caret().unwrap().set_position(CaretPos(3));
                rt.dispatch_event(&input_recipe::TextInput { text: "d".into() }.build());
                rt.dispatch_event(&input_recipe::TextInput { text: "e".into() }.build());
                rt.dispatch_event(
                    &input_recipe::KeyDown {
                        key: Key::Character("z".into()),
                        modifiers: accelerator(),
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(
                    handle.text().with(str::to_owned),
                    "abc",
                    "typing scope is restored across event dispatches"
                );
            }};
        }
        check_host!(text_field(EditHistory::new(GapBuffer::from("Aé🙂Z"))));
        check_host!(text_area(EditHistory::new(GapBuffer::from("Aé🙂Z"))));
        check_host!(rich_text_field(StyledString::with_text(
            "Aé🙂Z",
            RichStyle::plain()
        )));
        check_host!(rich_text_area(StyledString::with_text(
            "Aé🙂Z",
            RichStyle::plain()
        )));
    });
}

/// Reject ordinary model edits while exposing a valid styled model. Enter must
/// honor the fallible TextModel edit contract and preserve selection/caret.
struct RejectingStyled(StyledString);
impl openapp_text::TextModel for RejectingStyled {
    fn len(&self) -> openapp_text::BytePos {
        self.0.len()
    }
    fn text_slice(
        &self,
        range: std::ops::Range<openapp_text::BytePos>,
    ) -> std::borrow::Cow<'_, str> {
        self.0.text_slice(range)
    }
    fn replace(
        &mut self,
        _: std::ops::Range<openapp_text::BytePos>,
        _: &str,
    ) -> Result<openapp_text::BytePos, openapp_text::TextError> {
        Err(openapp_text::TextError::InvalidByteRange)
    }
    fn set_composition(&mut self, range: std::ops::Range<usize>, text: &str) {
        self.0.set_composition(range, text);
    }
    fn commit_composition(&mut self) {
        self.0.commit_composition();
    }
    fn composition_range(&self) -> Option<std::ops::Range<usize>> {
        self.0.composition_range()
    }
    fn prev_boundary(&self, pos: openapp_text::BytePos) -> openapp_text::BytePos {
        self.0.prev_boundary(pos)
    }
    fn next_boundary(&self, pos: openapp_text::BytePos) -> openapp_text::BytePos {
        self.0.next_boundary(pos)
    }
    fn version(&self) -> u64 {
        self.0.version()
    }
}
impl openapp_text::StyledTextModel for RejectingStyled {
    type Style = RichStyle;
    fn runs_in(
        &self,
        range: std::ops::Range<openapp_text::BytePos>,
    ) -> Box<dyn Iterator<Item = (std::ops::Range<openapp_text::BytePos>, &RichStyle)> + '_> {
        self.0.runs_in(range)
    }
    fn replace_styled(
        &mut self,
        _: std::ops::Range<openapp_text::BytePos>,
        _: &str,
        _: RichStyle,
    ) -> openapp_text::BytePos {
        panic!("Enter bypassed the fallible model edit")
    }
    fn set_style(&mut self, range: std::ops::Range<openapp_text::BytePos>, style: RichStyle) {
        self.0.set_style(range, style);
    }
    fn style_at(&self, pos: openapp_text::BytePos) -> &RichStyle {
        self.0.style_at(pos)
    }
    fn boundary_insertion_style(
        &self,
        pos: openapp_text::BytePos,
        mode: openapp_text::BoundaryInsertionStyle,
    ) -> RichStyle {
        self.0.boundary_insertion_style(pos, mode)
    }
}
#[test]
fn rich_enter_rejected_model_keeps_selection_and_caret() {
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::MAIN);
        let builder = rt.scope_run(|| {
            rich_text_area(RejectingStyled(StyledString::with_text(
                "Aé🙂Z",
                RichStyle::plain(),
            )))
        });
        let handle = builder.handle();
        let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
        rt.set_root(id);
        rt.focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));
        let caret = handle.caret().unwrap();
        caret.set_selection(CaretPos(3)..CaretPos(1));
        rt.dispatch_event(
            &input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(handle.text().with(str::to_owned), "Aé🙂Z");
        assert_eq!(caret.peek_position(), CaretPos(1));
        assert_eq!(caret.peek_selection(), Some(1..3));
    });
}

#[test]
fn bound_model_views_cancel_same_value_preedit_and_retire_independently() {
    use openapp_platform::UiEvent;
    use openapp_signals::{Signal, SignalRuntime};
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        macro_rules! check_bound {
            ($factory:path) => {{
                let mut rt = Runtime::new(WindowId::MAIN);
                let value = rt.scope_run(|| Signal::new("AéZ".to_string()));
                let builder = rt.scope_run(|| $factory(value.clone()));
                let handle = builder.handle();
                let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                rt.set_root(id);
                rt.focus_mut()
                    .focus(WidgetHandle::<dyn Widget>::from_id(id));
                handle
                    .caret()
                    .unwrap()
                    .set_selection(CaretPos(1)..CaretPos(2));
                rt.dispatch_event(&UiEvent::ImeComposition {
                    preedit: "Q".into(),
                    cursor: None,
                });
                assert!(handle.composition_range().is_some());
                value.set("AéZ".into());
                SignalRuntime::flush();
                assert_eq!(handle.composition_range(), None);
                assert_eq!(handle.text().with(str::to_owned), "AéZ");
                value.set("external 🙂".into());
                SignalRuntime::flush();
                assert_eq!(handle.text().with(str::to_owned), "external 🙂");
                rt.remove_widget(id);
                let mut painter = openapp_paint::test_support::mock::MockPainter::new();
                rt.tick(
                    &[],
                    openapp_geo::Size {
                        width: 300.0,
                        height: 80.0,
                    },
                    &mut painter,
                );
                assert_eq!(handle.widget_id(), None);
                handle.set_text("detached");
                SignalRuntime::flush();
                assert_eq!(handle.text().with(str::to_owned), "detached");
            }};
        }
        check_bound!(text_field_bound);
        check_bound!(text_area_bound);
        check_bound!(rich_text_field_bound);
        check_bound!(rich_text_area_bound);
    });
}

#[test]
fn rich_formatting_accepts_exact_accelerators_and_rejects_extra_modifiers() {
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        macro_rules! check_rich {
            ($factory:path) => {{
                let mut rt = Runtime::new(WindowId::MAIN);
                let builder = rt.scope_run(|| $factory(StyledString::with_text("é🙂", RichStyle::plain())));
                let handle = builder.handle(); let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                rt.set_root(id); rt.focus_mut().focus(WidgetHandle::<dyn Widget>::from_id(id));
                handle.select(0..2);
                rt.dispatch_event(&input_recipe::KeyDown { key: Key::Character("b".into()), modifiers: accelerator() | Modifiers::ALT, repeat: false }.build());
                assert!(!handle.style_at_for_test(0).bold);
                rt.dispatch_event(&input_recipe::KeyDown { key: Key::Character("B".into()), modifiers: accelerator(), repeat: false }.build());
                assert!(handle.style_at_for_test(0).bold);
                rt.dispatch_event(&input_recipe::KeyDown { key: Key::Character("b".into()), modifiers: accelerator() | Modifiers::SHIFT, repeat: false }.build());
                assert!(handle.style_at_for_test(0).bold, "Shift is not the bold chord");
            }};
        }
        check_rich!(rich_text_field);
        check_rich!(rich_text_area);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn both_password_fields_preserve_primary_and_refuse_middle_paste() {
    use openapp_platform::{Clipboard, MouseButton};
    openapp_test_worker::on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            macro_rules! secure {
                ($builder:expr) => {{
                    let mut rt = Runtime::new(WindowId::MAIN);
                    let builder = rt.scope_run(|| $builder.password(true));
                    let handle = builder.handle();
                    let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                    rt.set_root(id);
                    rt.focus_mut()
                        .focus(WidgetHandle::<dyn Widget>::from_id(id));
                    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
                    rt.tick(
                        &[],
                        openapp_geo::Size {
                            width: 300.0,
                            height: 60.0,
                        },
                        &mut painter,
                    );
                    Clipboard::set_primary_text("previous primary").unwrap();
                    rt.dispatch_event(
                        &input_recipe::KeyDown {
                            key: Key::Character("a".into()),
                            modifiers: accelerator(),
                            repeat: false,
                        }
                        .build(),
                    );
                    assert_eq!(
                        Clipboard::get_primary_text().as_deref(),
                        Some("previous primary"),
                        "secure selection is never published"
                    );
                    rt.dispatch_event(
                        &input_recipe::MouseDown {
                            pos: openapp_geo::space::Point::new(10.0, 10.0),
                            button: MouseButton::Middle,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    assert_eq!(handle.text().with(str::to_owned), "secret");
                    assert_eq!(
                        Clipboard::get_primary_text().as_deref(),
                        Some("previous primary")
                    );
                }};
            }
            secure!(text_field(EditHistory::new(GapBuffer::from("secret"))));
            secure!(rich_text_field(StyledString::with_text(
                "secret",
                RichStyle::plain()
            )));
        });
    });
}
