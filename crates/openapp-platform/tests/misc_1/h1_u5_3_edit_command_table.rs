//! Heat 1 lane A — U5-3: `EditCommand` is the one typed decoder of the six
//! edit commands, beside `Shortcut`.
//!
//! COMPILE-GATED: registered in `main.rs` by the U5-3 implementation commit
//! (the type does not exist at base).
//!
//! RULING APPLIED (heat 1 PLAN, owner can veto): `ModifierMatch::Exact`,
//! case-insensitive letters. Every platform arm runs on every host.

use openapp_geo::Platform;
use openapp_platform::{EditCommand, Key, Modifiers, Shortcut, UiEvent};

fn ch(c: &str) -> Key {
    Key::Character(c.to_string())
}
fn decode(c: &str, m: Modifiers, p: Platform) -> Option<EditCommand> {
    EditCommand::from_key(&ch(c), m, p)
}

#[test]
fn linux_ctrl_c_and_macos_command_c_are_copy_on_every_host() {
    // The Linux translator stamps Ctrl with its accelerator twin; a bare
    // physical Ctrl is the same chord there.
    assert_eq!(
        decode(
            "c",
            Modifiers::CTRL | Modifiers::ACCELERATOR,
            Platform::Linux
        ),
        Some(EditCommand::Copy)
    );
    assert_eq!(
        decode("c", Modifiers::CTRL, Platform::Linux),
        Some(EditCommand::Copy)
    );
    assert_eq!(
        decode(
            "c",
            Modifiers::CMD | Modifiers::ACCELERATOR,
            Platform::MacOs
        ),
        Some(EditCommand::Copy)
    );
    assert_eq!(
        decode("c", Modifiers::CMD, Platform::MacOs),
        Some(EditCommand::Copy)
    );
    assert_eq!(
        decode(
            "c",
            Modifiers::CTRL | Modifiers::ACCELERATOR,
            Platform::Windows
        ),
        Some(EditCommand::Copy)
    );
    // The other physical key is never the accelerator.
    assert_eq!(
        decode("c", Modifiers::CMD, Platform::Linux),
        None,
        "Super+C is not Copy on Linux"
    );
    assert_eq!(
        decode("c", Modifiers::CTRL, Platform::MacOs),
        None,
        "⌃C is not Copy on macOS"
    );
}

#[test]
fn exact_rejects_extra_modifiers_and_letters_are_case_insensitive() {
    let mac = Modifiers::CMD | Modifiers::ACCELERATOR;
    assert_eq!(
        decode("v", mac | Modifiers::ALT, Platform::MacOs),
        None,
        "⌘⌥V is not Paste (Exact)"
    );
    assert_eq!(
        decode("z", mac | Modifiers::CTRL, Platform::MacOs),
        None,
        "⌃⌘Z is not Undo (Exact)"
    );
    assert_eq!(
        decode("Z", mac | Modifiers::SHIFT, Platform::MacOs),
        Some(EditCommand::Redo),
        "⇧⌘Z with a `Z` payload"
    );
    assert_eq!(
        decode("z", mac | Modifiers::SHIFT, Platform::MacOs),
        Some(EditCommand::Redo)
    );
    assert_eq!(
        decode("A", mac, Platform::MacOs),
        Some(EditCommand::SelectAll)
    );
    assert_eq!(
        decode("c", mac | Modifiers::SHIFT, Platform::MacOs),
        None,
        "⇧⌘C is not Copy (Exact)"
    );
    let ctrl = Modifiers::CTRL | Modifiers::ACCELERATOR;
    assert_eq!(
        decode("Z", ctrl | Modifiers::SHIFT, Platform::Linux),
        Some(EditCommand::Redo),
        "Ctrl+Shift+Z"
    );
    assert_eq!(
        decode("y", ctrl, Platform::Windows),
        Some(EditCommand::Redo),
        "Ctrl+Y redo alias"
    );
    assert_eq!(
        decode("y", mac, Platform::MacOs),
        Some(EditCommand::Redo),
        "⌘Y redo alias"
    );
    assert_eq!(
        decode("z", Modifiers::NONE, Platform::MacOs),
        None,
        "a bare letter is text, not a command"
    );
}

#[test]
fn the_table_round_trips_its_canonical_chords_and_synthesized_key_downs() {
    let canonical = [
        (EditCommand::Undo, Modifiers::ACCELERATOR, "z"),
        (
            EditCommand::Redo,
            Modifiers::ACCELERATOR | Modifiers::SHIFT,
            "z",
        ),
        (EditCommand::Cut, Modifiers::ACCELERATOR, "x"),
        (EditCommand::Copy, Modifiers::ACCELERATOR, "c"),
        (EditCommand::Paste, Modifiers::ACCELERATOR, "v"),
        (EditCommand::SelectAll, Modifiers::ACCELERATOR, "a"),
    ];
    assert_eq!(EditCommand::all().len(), canonical.len());
    for (command, modifiers, letter) in canonical {
        assert_eq!(
            command.shortcut(),
            Shortcut::new(modifiers, ch(letter)),
            "{command:?}: canonical chord"
        );
        for platform in [Platform::MacOs, Platform::Windows, Platform::Linux] {
            let shortcut = command.shortcut();
            assert_eq!(
                EditCommand::from_key(&shortcut.key, shortcut.modifiers, platform),
                Some(command),
                "{command:?} on {platform:?}"
            );
            let UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
            } = command.key_down(platform)
            else {
                panic!("{command:?}: key_down synthesizes a KeyDown")
            };
            assert!(!repeat);
            let concrete = if platform.accelerator_is_command() {
                modifiers.cmd
            } else {
                modifiers.ctrl
            };
            assert!(
                modifiers.accelerator && concrete,
                "{command:?} on {platform:?}: the accelerator stamp carries the concrete twin"
            );
            assert_eq!(
                EditCommand::from_key(&key, modifiers, platform),
                Some(command),
                "{command:?} on {platform:?}: synthesis decodes back"
            );
        }
    }
}
