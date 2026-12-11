use openapp_platform::{ImeState, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_text::{CaretPos, EditHistory, GapBuffer, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::*;

#[test]
fn all_model_editors_share_preedit_cursor_cancellation_and_commit_policy() {
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        macro_rules! check {
            ($builder:expr, $single_line:expr) => {{
                let mut rt = Runtime::new(WindowId::MAIN);
                let read_only = rt.scope_run(|| Signal::new(false));
                let disabled = rt.scope_run(|| Signal::new(false));
                let builder = rt.scope_run(|| {
                    $builder
                        .read_only(read_only.clone())
                        .disabled(disabled.clone())
                        .max_length(5)
                });
                let handle = builder.handle();
                let id = rt.insert_dyn_scoped(Box::new(builder.build())).0;
                rt.set_root(id);
                rt.focus_mut()
                    .focus(WidgetHandle::<dyn Widget>::from_id(id));
                let caret = handle.caret().unwrap();
                for permission in [&read_only, &disabled] {
                    caret.set_selection(CaretPos(1)..CaretPos(2));
                    rt.dispatch_event(&UiEvent::ImeComposition {
                        preedit: "🙂\nX".into(),
                        cursor: Some((1, 5)),
                    });
                    assert_eq!(handle.text().with(str::to_owned), "A🙂\nXZ");
                    assert_eq!(
                        caret.peek_position(),
                        CaretPos(3),
                        "active range END in scalar units"
                    );
                    permission.set(true);
                    rt.dispatch_event(&UiEvent::ImeDisabled);
                    assert_eq!(rt.ime_state(), ImeState::Idle);
                    assert_eq!(
                        handle.text().with(str::to_owned),
                        "AéZ",
                        "cancel restores replaced selection even after permission revocation"
                    );
                    permission.set(false);
                    rt.focus_mut()
                        .focus(WidgetHandle::<dyn Widget>::from_id(id));
                }
                caret.set_selection(CaretPos(1)..CaretPos(2));
                rt.dispatch_event(&UiEvent::ImeCommit {
                    text: "Q\nR🙂extra".into(),
                });
                assert_eq!(
                    handle.text().with(str::to_owned),
                    if $single_line { "AQR🙂Z" } else { "AQ\nRZ" }
                );
                rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: openapp_platform::Key::Character("z".into()),
                        modifiers: openapp_platform::Modifiers::ACCELERATOR
                            | openapp_platform::Modifiers::accelerator_concrete(
                                openapp_geo::Platform::current(),
                            ),
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(handle.text().with(str::to_owned), "AéZ");
                assert_eq!(caret.peek_position(), CaretPos(1));
                caret.set_selection(CaretPos(1)..CaretPos(2));
                rt.dispatch_event(&UiEvent::ImeComposition {
                    preedit: "Q\nR🙂extra".into(),
                    cursor: None,
                });
                rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: openapp_platform::Key::ArrowRight,
                        modifiers: openapp_platform::Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let settled = handle.text().with(str::to_owned);
                assert_eq!(
                    settled,
                    if $single_line { "AQR🙂Z" } else { "AQ\nRZ" },
                    "local settlement shares native commit policy"
                );
                rt.dispatch_event(&UiEvent::ImeCommit {
                    text: "late native duplicate".into(),
                });
                assert_eq!(handle.text().with(str::to_owned), settled);
            }};
        }
        check!(text_field(EditHistory::new(GapBuffer::from("AéZ"))), true);
        check!(text_area(EditHistory::new(GapBuffer::from("AéZ"))), false);
        check!(
            rich_text_field(StyledString::with_text("AéZ", RichStyle::plain())),
            true
        );
        check!(
            rich_text_area(StyledString::with_text("AéZ", RichStyle::plain())),
            false
        );
    });
}

#[test]
fn row_and_column_share_boxed_children_and_opt_in_accessibility() {
    use openapp_widget::Accessible;
    openapp_test_worker::on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let widgets = rt.scope_run(|| {
            [
                Box::new(
                    row()
                        .child_boxed(Box::new(text("child")))
                        .accessibility_label("group"),
                ) as Box<dyn Widget>,
                Box::new(
                    column()
                        .child_boxed(Box::new(text("child")))
                        .accessibility_label("group"),
                ) as Box<dyn Widget>,
            ]
        });
        for widget in widgets {
            let (id, _) = rt.insert_dyn_scoped(widget);
            let arena = rt.arena();
            let widget = arena.get(id).unwrap();
            assert!(widget.ax_decl().opted_in());
            assert!(widget.accessibility().is_some());
            let mut children = Vec::new();
            widget.children(&mut children);
            assert_eq!(children.len(), 1);
        }
    });
}

#[test]
fn focus_handoff_cancels_preedit_when_the_outgoing_editor_can_no_longer_commit() {
    openapp_test_worker::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::MAIN);
        let (root, first, second, read_only) = rt.scope_run(|| {
            let read_only = Signal::new(false);
            let first =
                text_field(EditHistory::new(GapBuffer::from("first"))).read_only(read_only.clone());
            let second = text_field(EditHistory::new(GapBuffer::from("second")));
            let handles = (first.handle(), second.handle());
            (
                row().child(first.build()).child(second.build()),
                handles.0,
                handles.1,
                read_only,
            )
        });
        let id = rt.insert_dyn_scoped(Box::new(root)).0;
        rt.set_root(id);
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        let size = openapp_geo::Size {
            width: 400.0,
            height: 80.0,
        };
        rt.tick(&[], size, &mut painter);
        rt.focus_mut().focus(WidgetHandle::<dyn Widget>::from_id(
            first.widget_id().unwrap(),
        ));
        rt.tick(&[], size, &mut painter);
        first
            .caret()
            .unwrap()
            .set_selection(CaretPos(0)..CaretPos(5));
        rt.dispatch_event(&UiEvent::ImeComposition {
            preedit: "provisional".into(),
            cursor: None,
        });
        assert_eq!(first.text().with(str::to_owned), "provisional");
        read_only.set(true);
        rt.focus_mut().focus(WidgetHandle::<dyn Widget>::from_id(
            second.widget_id().unwrap(),
        ));
        rt.tick(&[], size, &mut painter);
        assert_eq!(
            rt.ime_state(),
            ImeState::Idle,
            "composition cannot migrate with focus"
        );
        assert_eq!(first.text().with(str::to_owned), "first");
        rt.dispatch_event(&UiEvent::ImeCommit {
            text: "provisional".into(),
        });
        assert_eq!(
            second.text().with(str::to_owned),
            "second",
            "the old composition's late commit is suppressed"
        );
    });
}
