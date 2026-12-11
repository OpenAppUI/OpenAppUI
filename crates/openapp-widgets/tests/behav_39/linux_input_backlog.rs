//! User-visible input witnesses through the production runtime and text host.
//! (The input recipes and the shared `MountSpec` installer are the one doors.)
#![cfg(target_os = "linux")]
use crate::common::on_main;
use openapp_geo::{space::Point, Size};
use openapp_platform::{Clipboard, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

#[test]
fn primary_selection_and_middle_paste_preserve_clipboard_and_cancelled_drag() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            Clipboard::set_text("regular clipboard").unwrap();
            let captured = std::rc::Rc::new(std::cell::RefCell::new(None));
            let capture = captured.clone();
            let app = WidgetApp::new(move || {
                let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from("abc")))
                    .auto_focus(true);
                let handle = builder.handle();
                let field = builder.build();
                *capture.borrow_mut() = Some(handle);
                WidgetApp::root(field)
            });
            let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
                width: 300.0,
                height: 100.0,
            })
            .install(app);
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let handle = captured.borrow().clone().unwrap();
            harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".into()),
                    modifiers: Modifiers::CTRL | Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
            assert_eq!(Clipboard::get_primary_text().as_deref(), Some("abc"));
            assert_eq!(Clipboard::get_text().as_deref(), Some("regular clipboard"));
            Clipboard::set_primary_text("汉😀").unwrap();
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(10.0, 20.0),
                    button: MouseButton::Middle,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            SignalRuntime::flush();
            assert_eq!(handle.text_signal().get(), "汉😀abc");
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(10.0, 20.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let before = handle.selection_signal().get();
            harness.dispatch_event(&UiEvent::PointerCancelled);
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(290.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                handle.selection_signal().get(),
                before,
                "cancelled contact cannot extend the selection"
            );
        })
    });
}

#[test]
fn disabled_text_field_refuses_middle_button_primary_paste() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            Clipboard::set_primary_text("must not insert").unwrap();
            let captured = std::rc::Rc::new(std::cell::RefCell::new(None));
            let capture = captured.clone();
            let app = WidgetApp::new(move || {
                let builder =
                    text_field(EditHistory::new(openapp_text::GapBuffer::from("unchanged")))
                        .disabled(true);
                *capture.borrow_mut() = Some(builder.handle());
                WidgetApp::root(builder.build())
            });
            let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
                width: 300.0,
                height: 100.0,
            })
            .install(app);
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(10.0, 20.0),
                    button: MouseButton::Middle,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            SignalRuntime::flush();
            assert_eq!(
                captured.borrow().as_ref().unwrap().text_signal().get(),
                "unchanged"
            );
            assert_eq!(
                Clipboard::get_primary_text().as_deref(),
                Some("must not insert")
            );
        })
    });
}

#[test]
fn alt_f_f10_arrows_and_altgr_use_drawn_menu_dispatch() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let fired = std::rc::Rc::new(std::cell::Cell::new(0));
        let action = fired.clone();
        let def = MenuDef::new(
            "Main",
            vec![
                MenuItem::submenu(MenuDef::new(
                    "&File",
                    vec![MenuItem::item("&Open", None, "u48.fixture.crates.openapp-widgets.tests.behav_39.linux_input_backlog.rs:121", openapp_signals::Event::new())],
                )),
                MenuItem::submenu(MenuDef::new(
                    "&Edit",
                    vec![{
        let __u48_label = "Copy";
        let __u48_shortcut = None;
        let __u48_callback = move || {
                        action.set(action.get() + 1)
                    };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_39.linux_input_backlog.rs:125", __u48_sink)
    }],
                )),
            ],
        );
        openapp_platform_services::menu::registry::register_menu_bar(WindowId::MAIN, def);
        let body = std::rc::Rc::new(std::cell::RefCell::new(None));
        let capture = body.clone();
        let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
            width: 300.0,
            height: 200.0,
        })
        .install(
            WidgetApp::new(move || {
                let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from("body")))
                    .auto_focus(true);
                *capture.borrow_mut() = Some(builder.handle());
                WidgetApp::root(builder.build())
            })
            .menu_bar_presentation(openapp_widget::MenuBarPresentation::Custom(
                openapp_widget::MenuBarFactory::new(|_, _| {
                    Box::new(openapp_widgets::MenuBar::auto())
                }),
            )),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let key = |key, modifiers| {
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        };
        harness.dispatch_event(&key(
            Key::Character("f".into()),
            Modifiers::CTRL | Modifiers::ALT,
        ));
        assert_eq!(
            harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .popup_stack_depth(),
            0
        );
        harness.dispatch_event(&key(Key::Character("f".into()), Modifiers::ALT));
        // Signal-driven menu popups mount in the receiving frame.
        harness.tick_until_idle();
        assert_eq!(
            harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .popup_stack_depth(),
            1
        );
        harness.dispatch_event(&key(Key::Escape, Modifiers::NONE));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        harness.dispatch_event(&key(Key::F10, Modifiers::NONE));
        harness.dispatch_event(&key(Key::Character("q".into()), Modifiers::NONE));
        harness.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "q".into() }.build(),
        );
        assert_eq!(
            body.borrow().as_ref().unwrap().text_signal().get(),
            "body",
            "bar focus owns unmatched text input"
        );
        harness.dispatch_event(&key(Key::Backspace, Modifiers::NONE));
        assert_eq!(
            body.borrow().as_ref().unwrap().text_signal().get(),
            "body",
            "bar focus cannot delete text in the previous field"
        );
        harness.dispatch_event(&key(Key::ArrowRight, Modifiers::NONE));
        harness.dispatch_event(&key(Key::ArrowDown, Modifiers::NONE));
        harness.tick_until_idle();
        assert_eq!(
            harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .popup_stack_depth(),
            1
        );
        harness.dispatch_event(&key(Key::Enter, Modifiers::NONE));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            fired.get(),
            1,
            "keyboard menu owns and activates its first item"
        );
        assert_eq!(
            harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .popup_stack_depth(),
            0
        );
        harness.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "z".into() }.build(),
        );
        assert!(
            body.borrow()
                .as_ref()
                .unwrap()
                .text_signal()
                .get()
                .with(|text| text.contains('z')),
            "menu dismissal restores text editing"
        );
        openapp_platform_services::menu::registry::clear_menu_bar(WindowId::MAIN);
    });
}

#[test]
fn password_focus_publishes_native_purpose_and_preserves_primary() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            Clipboard::set_primary_text("previous selection").unwrap();
            let purposes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let allowed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let app = WidgetApp::new(|| {
                WidgetApp::root(
                    openapp_widgets::column()
                        .child(
                            text_field(EditHistory::new(openapp_text::GapBuffer::from("plain")))
                                .auto_focus(true)
                                .build(),
                        )
                        .child(
                            text_field(EditHistory::new(openapp_text::GapBuffer::from("secret")))
                                .password(true)
                                .select_all_on_focus(true)
                                .build(),
                        ),
                )
            });
            let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
                width: 300.0,
                height: 200.0,
            })
            .install(app);
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let purpose_capture = purposes.clone();
            let allowed_capture = allowed.clone();
            runtime.bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_observer(std::rc::Rc::new(
                    move |event| {
                        match event {
                            openapp_widgets_testkit::WindowSinkEvent::ImePurpose(value) => {
                                purpose_capture.borrow_mut().push(value)
                            }
                            openapp_widgets_testkit::WindowSinkEvent::ImeAllowed(value) => {
                                allowed_capture.borrow_mut().push(value)
                            }
                            _ => {}
                        }
                        true
                    },
                )),
            ));
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            assert_eq!(purposes.borrow().last(), Some(&false));
            assert_eq!(allowed.borrow().last(), Some(&true));
            harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            assert_eq!(purposes.borrow().last(), Some(&true));
            assert_eq!(allowed.borrow().last(), Some(&false));
            assert_eq!(
                Clipboard::get_primary_text().as_deref(),
                Some("previous selection"),
                "selected passwords never reach PRIMARY"
            );
            harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::SHIFT,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            assert_eq!(purposes.borrow().last(), Some(&false));
            assert_eq!(allowed.borrow().last(), Some(&true));
        })
    });
}
