//! Windows-port Wave 3 (plat-08): a `Shortcut` renders per PLATFORM — glyphs
//! on macOS (`⇧⌘Z`), `Ctrl+Shift+Z` words on Windows / Linux — through
//! `display_for(Platform)`, so both arms are pinned on every host and
//! `Display` is just the current platform's arm. The virtual accelerator is
//! ⌘ on macOS and Ctrl elsewhere; a CONCRETE `cmd` (the Super/Win key) is
//! `Win` on Windows, because there it is not the accelerator.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 3, plat-08).

use openapp_geo::Platform;
use openapp_platform::{Key, Modifiers, Shortcut};

fn sc(m: Modifiers, key: Key) -> Shortcut {
    Shortcut::new(m, key)
}

#[test]
fn accelerator_shift_z_renders_per_platform() {
    let redo = sc(
        Modifiers::ACCELERATOR | Modifiers::SHIFT,
        Key::Character("z".into()),
    );
    assert_eq!(redo.display_for(Platform::Windows), "Ctrl+Shift+Z");
    assert_eq!(redo.display_for(Platform::Linux), "Ctrl+Shift+Z");
    assert_eq!(redo.display_for(Platform::MacOs), "⇧⌘Z");
}

#[test]
fn concrete_super_is_win_off_macos_and_command_on_macos() {
    let s = sc(Modifiers::CMD, Key::Character("x".into()));
    assert_eq!(s.display_for(Platform::Windows), "Win+X");
    assert_eq!(s.display_for(Platform::MacOs), "⌘X");
    // Concrete Ctrl and the virtual accelerator collapse to ONE "Ctrl".
    let both = sc(
        Modifiers::CTRL | Modifiers::ACCELERATOR,
        Key::Character("c".into()),
    );
    assert_eq!(both.display_for(Platform::Windows), "Ctrl+C");
    assert_eq!(both.display_for(Platform::MacOs), "⌃⌘C");
}

#[test]
fn word_form_orders_ctrl_alt_shift_win_and_names_keys() {
    let all = Modifiers::NONE
        .with_shift(true)
        .with_ctrl(true)
        .with_alt(true)
        .with_cmd(true)
        .with_accelerator(true);
    assert_eq!(
        sc(all, Key::ArrowLeft).display_for(Platform::Windows),
        "Ctrl+Alt+Shift+Win+Left"
    );
    let words = [
        (Key::Delete, "Del"),
        (Key::Escape, "Esc"),
        (Key::Enter, "Enter"),
        (Key::Backspace, "Backspace"),
        (Key::PageDown, "PgDn"),
        (Key::Home, "Home"),
        (Key::Tab, "Tab"),
        (Key::F5, "F5"),
        (Key::Space, "Space"),
        (Key::Named("MediaPlayPause".into()), "MediaPlayPause"),
    ];
    for (key, expected) in words {
        assert_eq!(
            sc(Modifiers::ACCELERATOR, key.clone()).display_for(Platform::Windows),
            format!("Ctrl+{expected}"),
            "{key:?}"
        );
    }
}

#[test]
fn display_is_the_current_platform_arm() {
    let s = sc(Modifiers::ACCELERATOR, Key::Character("q".into()));
    assert_eq!(s.to_string(), s.display_for(Platform::current()));
    assert_eq!(
        Platform::current().accelerator_is_command(),
        cfg!(target_os = "macos")
    );
}
