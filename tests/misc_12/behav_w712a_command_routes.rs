//! W7-12a: physical shortcuts and the native standard menu use focused edit actions.
#![forbid(unsafe_code)]
use openapp::{Key, Modifiers, Signal, Size, WidgetApp};
use openapp_widgets_testkit::{on_main, MountSpec};
#[test]
fn standard_edit_menu_and_command_z_undo_the_focused_field() {
    on_main(|| {
        let value = Signal::new("hello".to_owned());
        let input = value.clone();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                openapp::text_field_bound(input)
                    .auto_focus(true)
                    .caret_to_end_on_focus(true)
                    .build(),
            )
        })
        .with_menu_bar(openapp::standard_menu_bar().build())
        .menu_bar_presentation(openapp::MenuBarPresentation::Native);
        let mut h = MountSpec::new(Size {
            width: 260.0,
            height: 80.0,
        })
        .install(app);
        h.type_str("!");
        h.tick_until_idle();
        assert_eq!(value.get(), "hello!");
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: Modifiers::ACCELERATOR,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            value.get(),
            "hello",
            "Cmd+Z must undo under the standard Edit menu"
        );
        h.type_str("!");
        h.tick_until_idle();
        assert_eq!(value.get(), "hello!");
        // The native menu's actual callback queues through this same door.
        openapp_platform_services::dispatch_menu_role(openapp::MenuRole::Undo);
        h.tick_until_idle();
        assert_eq!(
            value.get(),
            "hello",
            "native Undo must act on the focused field"
        );
    });
}
#[test]
fn stock_palette_opener_is_rebindable_and_does_not_claim_the_old_chord() {
    on_main(|| {
        let visible = Signal::new(false);
        openapp::register_action(
            openapp::ActionDef::palette("w712.palette", visible.clone())
                .shortcut(openapp::Shortcut::new(
                    Modifiers::ACCELERATOR | Modifiers::SHIFT,
                    Key::Character("k".into()),
                ))
                .owner_window(openapp::WindowId::MAIN),
        );
        let app = WidgetApp::new_once(|| WidgetApp::root(openapp::text("Palette route")));
        let mut h = MountSpec::new(Size {
            width: 200.0,
            height: 80.0,
        })
        .install(app);
        for key in ["p", "k"] {
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(key.into()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
            h.tick_until_idle();
            assert!(
                !visible.get(),
                "only the registered chord may open the palette"
            );
        }
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("k".into()),
                modifiers: Modifiers::ACCELERATOR | Modifiers::SHIFT,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert!(visible.get());
    });
}
