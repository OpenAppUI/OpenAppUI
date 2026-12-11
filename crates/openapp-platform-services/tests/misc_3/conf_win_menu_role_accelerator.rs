//! Windows-port Wave 2 (svc-07): the predefined menu roles are authored with
//! the VIRTUAL accelerator (`Modifiers::ACCELERATOR` — ⌘ on macOS, Ctrl
//! elsewhere), never the concrete `CMD` bit, so the in-canvas chord matcher
//! and the collision guard resolve the same physical key on every host and
//! Ctrl+W / Ctrl+Q / Ctrl+Z work on Windows.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, svc-07).

use openapp_platform::{Key, Modifiers};
use openapp_platform_services::MenuRole;

const WITH_SHORTCUT: [(MenuRole, &str); 9] = [
    (MenuRole::Undo, "z"),
    (MenuRole::Redo, "z"),
    (MenuRole::Cut, "x"),
    (MenuRole::Copy, "c"),
    (MenuRole::Paste, "v"),
    (MenuRole::SelectAll, "a"),
    (MenuRole::CloseWindow, "w"),
    (MenuRole::Minimize, "m"),
    (MenuRole::Quit, "q"),
];

#[test]
fn every_role_shortcut_is_virtual_accelerator_not_cmd() {
    for (role, ch) in WITH_SHORTCUT {
        let sc = role
            .shortcut()
            .unwrap_or_else(|| panic!("{role:?} has a shortcut"));
        assert!(sc.modifiers.accelerator, "{role:?}: ACCELERATOR set");
        assert!(
            !sc.modifiers.cmd,
            "{role:?}: concrete CMD must not be baked in"
        );
        assert!(
            !sc.modifiers.ctrl,
            "{role:?}: concrete CTRL must not be baked in"
        );
        assert!(!sc.modifiers.alt, "{role:?}: no ALT");
        assert_eq!(sc.key, Key::Character(ch.to_string()), "{role:?}: key");
        assert_eq!(
            sc.modifiers.shift,
            role == MenuRole::Redo,
            "{role:?}: only Redo carries SHIFT"
        );
    }
    assert_eq!(MenuRole::Zoom.shortcut(), None, "Zoom has no chord");
}

/// The rendered form keeps the ⌘ glyph on macOS: ACCELERATOR displays as ⌘
/// (Apple's modifier order puts ⇧ before ⌘). Windows/Linux rendering is
/// plat-08's.
#[cfg(target_os = "macos")]
#[test]
fn macos_display_still_renders_the_command_glyph() {
    assert_eq!(MenuRole::Cut.shortcut().unwrap().to_string(), "⌘X");
    assert_eq!(MenuRole::Redo.shortcut().unwrap().to_string(), "⇧⌘Z");
}

/// `Modifiers::ACCELERATOR | SHIFT` is what Redo authors — the OR keeps the
/// virtual bit (a regression that rebuilt Redo from CMD would drop it).
#[test]
fn redo_composes_accelerator_with_shift() {
    let redo = MenuRole::Redo.shortcut().unwrap().modifiers;
    assert_eq!(redo, Modifiers::ACCELERATOR | Modifiers::SHIFT);
}
