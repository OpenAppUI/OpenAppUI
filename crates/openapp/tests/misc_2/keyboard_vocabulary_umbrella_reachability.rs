//! Umbrella reachability witness — the keyboard-accelerator vocabulary
//! (`Shortcut` / `Key` / `Modifiers`) + the `KeyEvent` payload must reach app
//! code at BOTH umbrella sites per Doctrine rule 9 ("reachability is BOTH
//! crates"):
//!
//!   (1) the crate root — `use openapp::{Shortcut, Key, Modifiers, KeyEvent};`
//!   (2) the prelude    — `use openapp::prelude::*;`
//!
//! Unlike the SOURCE-PRESENCE witnesses used for not-yet-existing symbols (e.g.
//! `dock_public_surface_both_sites.rs`), every symbol here EXISTS, so this is a
//! stronger COMPILE-LEVEL witness: the two modules below only type-check if
//! each path resolves. Removing the prelude fold-in (`pub use crate::{Key,
//! Modifiers, Shortcut};` in `openapp/src/lib.rs`'s `pub mod prelude`) fails the
//! `prelude_site` module to compile; removing a crate-root re-export fails the
//! `crate_root_site` module — either way `cargo test -p openapp` goes RED
//! (AP#18 revert-replay). The dead-code functions are never called (widget
//! construction is session-only), so their bodies are compile-checked only; the
//! runnable `#[test]` exercises the value paths that need no session.

#![forbid(unsafe_code)]

// ── SITE 1 — crate root: `openapp::{…}` resolves each name directly. ──────────
mod crate_root_site {
    use openapp::{Key, KeyEvent, Modifiers, Shortcut};

    #[allow(dead_code)]
    fn names_resolve_at_crate_root() {
        // The keyboard-accelerator vocabulary + its constructor.
        let sc = Shortcut::new(Modifiers::ACCELERATOR, Key::Character("r".to_string()));
        let _ = format!("{sc}");
        // The on_key payload + its fields, reachable from the crate root.
        fn _reads_key_event(ev: &KeyEvent) -> (bool, &Key, &Modifiers) {
            (ev.repeat, &ev.key, &ev.modifiers)
        }
    }
}

// ── SITE 2 — prelude: `use openapp::prelude::*;` reaches the SAME surface, ────
// plus the two end-to-end idioms the fold-in exists to enable:
//   • the gap #2 Cmd+R case — `button(..).shortcut(Shortcut::new(Modifiers,
//     Key))` built from the glob alone (previously needed a second explicit
//     `use openapp::Shortcut;`), and
//   • the gap #1 hook — `container().keys(KeyClaim)` + `key_pressed() -> Event<KeyEvent>`.
mod prelude_site {
    use openapp::prelude::*;

    #[allow(dead_code)]
    fn cmd_r_button_and_on_key_from_prelude_glob() {
        // Cmd+R (Ctrl+R off macOS) command shortcut on a toolbar button —
        // reachable from the prelude glob alone after the fold-in.
        let _refresh = button("Refresh").shortcut(Shortcut::new(
            Modifiers::ACCELERATOR,
            Key::Character("r".to_string()),
        ));

        // The focus-scoped keyboard hook (owner ruling #1 shape: the declared
        // `KeyClaim` + the `key_pressed()` one-shot) + its `KeyEvent` payload,
        // prelude-only.
        let nav = container().keys(KeyClaim::Only(vec![Key::Enter]));
        let _pressed: Event<KeyEvent> = nav.key_pressed();
    }
}

/// Runnable green so `cargo test` reports a real pass and AP#18 has a named
/// target. Exercises only the value paths (no widget/session needed): the
/// `Shortcut` built from the prelude glob renders its macOS glyph, and a
/// `KeyEvent` round-trips its fields.
///
/// Rendering is platform-aware (`Display` is `display_for(Platform::current())`,
/// Windows-port plat-08): ACCELERATOR is ⌘ on macOS and Ctrl elsewhere, so the
/// glyph is pinned through `display_for(Platform::MacOs)` and `Display` is pinned
/// to the host's form. The literal `"⌘R"` on `Display` failed off macOS.
#[test]
fn keyboard_vocabulary_reaches_both_umbrella_sites() {
    use openapp::prelude::*;
    use openapp_geo::Platform;

    let sc = Shortcut::new(Modifiers::ACCELERATOR, Key::Character("r".to_string()));
    assert_eq!(
        sc.display_for(Platform::MacOs),
        "⌘R",
        "the prelude-reached Shortcut must build + render (ACCELERATOR → ⌘, \
         Character(\"r\") → R)"
    );
    assert_eq!(
        format!("{sc}"),
        sc.display_for(Platform::current()),
        "Display renders for the host platform"
    );

    let ev = KeyEvent::new(Key::Enter, Modifiers::NONE, false);
    assert!(matches!(ev.key, Key::Enter));
    assert!(!ev.repeat);
    assert!(!ev.modifiers.shift);
}
