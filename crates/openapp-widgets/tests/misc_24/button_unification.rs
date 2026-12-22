//! Mounted behavior of the shared control policies, retaining their different contracts.
use openapp_geo::Size;
use openapp_platform::{input_recipe, AxGesture, AxTarget, Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};

fn mounted(build: impl FnOnce() -> Box<dyn Widget>) -> (Runtime, openapp_geo::WidgetId) {
    let mut runtime = Runtime::new(WindowId::MAIN);
    let view = runtime.scope_run(build);
    let id = runtime.insert_dyn_scoped(view).0;
    runtime.set_root(id);
    runtime.tick(
        &[],
        Size {
            width: 240.0,
            height: 80.0,
        },
        &mut openapp_paint::test_support::MockPainter::new(),
    );
    runtime.set_focus(Some(id));
    (runtime, id)
}
fn key(runtime: &mut Runtime, key: Key, repeat: bool) {
    runtime.tick(
        &[
            input_recipe::KeyDown {
                key: key.clone(),
                modifiers: Modifiers::NONE,
                repeat,
            }
            .build(),
            input_recipe::KeyUp {
                key,
                modifiers: Modifiers::NONE,
            }
            .build(),
        ],
        Size {
            width: 240.0,
            height: 80.0,
        },
        &mut openapp_paint::test_support::MockPainter::new(),
    );
}
#[test]
fn activation_preserves_checkbox_enter_and_suppresses_repeats_and_disabled_input() {
    openapp_test_worker::on_main(|| {
        for kind in 0..3 {
            for disabled in [false, true] {
                let state = Signal::new(false);
                let bound = state.clone();
                let (mut runtime, id) = mounted(|| match kind {
                    0 => Box::new(openapp_widgets::checkbox("Choice", bound).disabled(disabled)),
                    1 => Box::new(
                        openapp_widgets::switch(bound)
                            .label("Choice")
                            .disabled(disabled),
                    ),
                    _ => {
                        Box::new(openapp_widgets::toggle_button("Choice", bound).disabled(disabled))
                    }
                });
                key(&mut runtime, Key::Space, true);
                assert!(!state.peek(), "repeat must never activate");
                key(&mut runtime, Key::Enter, false);
                assert_eq!(state.peek(), kind != 0 && !disabled);
                key(&mut runtime, Key::Space, false);
                assert_eq!(state.peek(), kind == 0 && !disabled);
                let before = state.peek();
                runtime.ax_enqueue_action(AxTarget::Widget(id), AxGesture::Press);
                runtime.tick(
                    &[],
                    Size {
                        width: 240.0,
                        height: 80.0,
                    },
                    &mut openapp_paint::test_support::MockPainter::new(),
                );
                assert_eq!(state.peek(), if disabled { before } else { !before });
            }
        }
    });
}
#[test]
fn primary_release_outside_and_secondary_release_never_toggle() {
    openapp_test_worker::on_main(|| {
        for kind in 0..3 {
            let state = Signal::new(false);
            let bound = state.clone();
            let (mut runtime, _) = mounted(|| match kind {
                0 => Box::new(openapp_widgets::checkbox("Choice", bound)),
                1 => Box::new(openapp_widgets::switch(bound).label("Choice")),
                _ => Box::new(openapp_widgets::toggle_button("Choice", bound)),
            });
            for (button, outside) in [
                (MouseButton::Right, false),
                (MouseButton::Left, true),
                (MouseButton::Left, false),
            ] {
                let inside = openapp_geo::space::Point::new(10.0, 10.0);
                let release = if outside {
                    openapp_geo::space::Point::new(1000.0, 1000.0)
                } else {
                    inside
                };
                runtime.tick(
                    &[
                        input_recipe::MouseDown {
                            pos: inside,
                            button,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                        input_recipe::MouseUp {
                            pos: release,
                            button,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    ],
                    Size {
                        width: 240.0,
                        height: 80.0,
                    },
                    &mut openapp_paint::test_support::MockPainter::new(),
                );
                assert_eq!(state.peek(), button == MouseButton::Left && !outside);
            }
        }
    });
}
#[test]
fn choice_adapter_preserves_radio_checked_and_tab_selected_and_ax_click() {
    openapp_test_worker::on_main(|| {
        for radio in [true, false] {
            let selected = Signal::new(99);
            let bound = selected.clone();
            let (mut runtime, id) = mounted(|| {
                if radio {
                    Box::new(
                        openapp_widgets::radio_group(bound)
                            .option(0, "A")
                            .option(1, "B"),
                    )
                } else {
                    Box::new(
                        openapp_widgets::segmented_control(bound)
                            .segment(0, "A")
                            .segment(1, "B"),
                    )
                }
            });
            key(&mut runtime, Key::Space, false);
            assert_eq!(
                selected.peek(),
                0,
                "missing selection confirms first choice"
            );
            let next = if radio {
                Key::ArrowDown
            } else {
                Key::ArrowRight
            };
            key(&mut runtime, next, true);
            assert_eq!(selected.peek(), 1, "a held arrow keeps stepping");
            key(&mut runtime, Key::Home, false);
            key(&mut runtime, Key::End, false);
            assert_eq!(selected.peek(), 1);
            let arena = runtime.arena();
            let items = arena.get(id).unwrap().accessibility_items().unwrap();
            let node = &items.items[1].node;
            assert_eq!(
                node.role,
                if radio {
                    openapp_a11y::AxRole::RadioButton
                } else {
                    openapp_a11y::AxRole::Tab
                }
            );
            assert_eq!(node.state.selected, !radio);
            assert_eq!(node.state.checked.is_some(), radio);
            drop(arena);
            runtime.ax_enqueue_action(
                AxTarget::Item {
                    owner: id,
                    key: openapp_widget::ax_key(&0usize),
                },
                AxGesture::Press,
            );
            runtime.tick(
                &[],
                Size {
                    width: 240.0,
                    height: 80.0,
                },
                &mut openapp_paint::test_support::MockPainter::new(),
            );
            assert_eq!(selected.peek(), 0);
        }
    });
}
#[test]
fn button_style_and_widget_enums_are_identical_types() {
    fn widget_size(value: openapp_style::ControlSize) -> openapp_widgets::ControlSize {
        value
    }
    fn widget_variant(value: openapp_style::ButtonVariantKind) -> openapp_widgets::ButtonVariant {
        value
    }
    assert_eq!(
        widget_size(Default::default()),
        openapp_widgets::ControlSize::Medium
    );
    assert_eq!(
        widget_variant(Default::default()),
        openapp_widgets::ButtonVariant::Primary
    );
    assert_eq!(openapp_widgets::ControlSize::Small.font_scale(), 0.875);
    assert_eq!(openapp_widgets::ControlSize::Large.font_scale(), 1.125);
}

#[test]
fn empty_radio_consumes_choice_keys_while_empty_tabs_bubble() {
    openapp_test_worker::on_main(|| {
        for radio in [true, false] {
            let (mut runtime, _) = mounted(|| {
                if radio {
                    Box::new(openapp_widgets::radio_group(Signal::new(0)))
                } else {
                    Box::new(openapp_widgets::segmented_control(Signal::new(0)))
                }
            });
            for key in [Key::Space, Key::Home, Key::ArrowDown] {
                let result = runtime.dispatch_event(
                    &input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(
                    result,
                    if radio {
                        openapp_widget::EventResult::Handled
                    } else {
                        openapp_widget::EventResult::Ignored
                    }
                );
            }
        }
    });
}
