//! Windows-port Wave 3 (plat-09): keyboard parity of the text widgets. The
//! caret-navigation modifier map and the in-widget accelerator chords are
//! resolved against a `Platform` VALUE (pinned per test with
//! `caret_nav_platform_for_test`), so both arms are driven on every host:
//! Ctrl+Left is a word step on Windows, ⌥+Left stays the macOS word step,
//! and Ctrl+Z undoes in a CodeArea on Windows.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 3, plat-09).

use openapp_geo::{Platform, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key, Modifiers};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{caret_nav_platform_for_test, code_area, column, text, text_field};

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 200.0,
};

fn rect_of(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
}

/// The host's physical accelerator chord as the translation layer produces
/// it for `platform`: ⌘ (+accelerator) on macOS, Ctrl (+accelerator) else.
fn accel_for(platform: Platform) -> Modifiers {
    Modifiers::NONE
        .with_cmd(platform.accelerator_is_command())
        .with_ctrl(!platform.accelerator_is_command())
        .with_accelerator(true)
}

/// TextField "foo bar", caret at end: the word-step chord of each platform
/// lands on byte 4, and the OTHER platform's chord does not.
#[test]
fn word_step_chord_is_alt_on_macos_and_ctrl_on_windows() {
    let (mac_alt, mac_ctrl, win_ctrl, win_alt) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "foo bar".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let app =
            WidgetApp::new_once(move || WidgetApp::root(column().child(text("l")).child(field)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let id = handle.widget_id().expect("field minted a WidgetId");
        let r = rect_of(&mut h, id);
        h.click_at(openapp_geo::space::Point::new(
            r.origin.x + 3.0,
            r.origin.y + r.size.height / 2.0,
        ));
        let caret = handle.caret().expect("focused field has a caret");

        let mut probe = |platform: Platform, mods: Modifiers| -> usize {
            caret_nav_platform_for_test(Some(platform));
            caret.set_position(CaretPos(7));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowLeft;
                let __w606_input_1 = mods;
                let key: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            h.tick();
            caret.position_value().0
        };
        let mac_alt = probe(Platform::MacOs, Modifiers::ALT);
        let mac_ctrl = probe(Platform::MacOs, Modifiers::CTRL);
        let win_ctrl = probe(Platform::Windows, accel_for(Platform::Windows));
        let win_alt = probe(Platform::Windows, Modifiers::ALT);
        caret_nav_platform_for_test(None);
        (mac_alt, mac_ctrl, win_ctrl, win_alt)
    });
    assert_eq!(
        mac_alt, 4,
        "macOS: ⌥← is a word step (guards the mac idiom)"
    );
    assert_eq!(mac_ctrl, 6, "macOS: ⌃← is NOT a word step (a grapheme)");
    assert_eq!(
        win_ctrl, 4,
        "Windows: Ctrl+← is a word step (was: grapheme, RED before plat-09)"
    );
    assert_eq!(
        win_alt, 6,
        "Windows: Alt+← is a grapheme step (Alt is the mnemonic key)"
    );
}

/// CodeArea: the platform's accelerator+Z undoes the last edit; the other
/// platform's primary key does not (the chord passes through unhandled).
#[test]
fn code_area_undo_fires_on_ctrl_z_on_windows_and_cmd_z_on_macos() {
    let (win_ctrl_z, win_cmd_z, mac_cmd_z, mac_ctrl_z) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        // The CodeArea IS the root: it fills the window, so a click near the
        // origin focuses it.
        let area = code_area(EditHistory::new(openapp_text::GapBuffer::from(
            "abc".to_string(),
        )));
        let app = WidgetApp::new_once(move || WidgetApp::root(area));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.click_at(openapp_geo::space::Point::new(8.0, 8.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let mut undo_after_typing = |platform: Platform, mods: Modifiers| -> EventResult {
            caret_nav_platform_for_test(Some(platform));
            let typed = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "x".to_string(),
                }
                .build(),
            );
            assert_eq!(
                typed,
                EventResult::Handled,
                "typing lands in the focused CodeArea"
            );
            h.tick();
            let r = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("z".into());
                let __w606_input_1 = mods;
                let key: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            h.tick();
            r
        };
        let win_ctrl_z = undo_after_typing(Platform::Windows, accel_for(Platform::Windows));
        let win_cmd_z = undo_after_typing(Platform::Windows, Modifiers::CMD);
        let mac_cmd_z = undo_after_typing(Platform::MacOs, accel_for(Platform::MacOs));
        let mac_ctrl_z = undo_after_typing(Platform::MacOs, Modifiers::CTRL);
        caret_nav_platform_for_test(None);
        (win_ctrl_z, win_cmd_z, mac_cmd_z, mac_ctrl_z)
    });
    assert_eq!(
        win_ctrl_z,
        EventResult::Handled,
        "Windows: Ctrl+Z undoes (RED before plat-09)"
    );
    assert_ne!(
        win_cmd_z,
        EventResult::Handled,
        "Windows: a bare Win+Z is not the undo chord"
    );
    assert_eq!(mac_cmd_z, EventResult::Handled, "macOS: ⌘Z undoes");
    assert_ne!(
        mac_ctrl_z,
        EventResult::Handled,
        "macOS: ⌃Z is not the undo chord"
    );
}
