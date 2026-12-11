//! Keyboard accelerator for menu items, actions and buttons.
//!
//! `Shortcut` is the one accelerator type, composed from the existing
//! `Modifiers` + `Key`. Menu items, action definitions, buttons and the
//! standard edit commands all carry this single type.
//!
//! `Display` renders the running host's form: macOS glyphs (`⌘X`, `⌘⇧Z`,
//! `⌃⌥⇧F`) on macOS, `+`-joined word tokens (`Ctrl+X`, `Ctrl+Shift+Z`)
//! on Windows and Linux. [`Shortcut::display_for`] renders for a named
//! platform.
//!
//! # Routing
//!
//! `Shortcut` is the label/identity type; keyboard-accelerator *routing*
//! is performed by its consumers: the native menu bar (the host's key
//! equivalents), the runtime's menu-accelerator pre-pass, and the in-canvas
//! `Menu` while a menu is open. This module itself only renders and matches
//! chords; it binds no keys.

use std::fmt;

use crate::event::{Key, Modifiers};
use openapp_geo::Platform;

/// How an event's modifiers are compared with a requested chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ModifierMatch {
    /// Equal after folding the platform's accelerator and physical twin.
    /// Shift, Alt and the other physical modifier remain extra bits.
    #[default]
    Exact,
    /// Every requested bit is present; extra event bits are permitted.
    Superset,
}

// One representation for all comparisons. The virtual bit and ONLY its
// platform primary twin are equivalent; the other physical key is preserved.
fn canonical_modifiers(mut modifiers: Modifiers, platform: Platform) -> Modifiers {
    if platform.accelerator_is_command() {
        modifiers.accelerator |= modifiers.cmd;
        modifiers.cmd = false;
    } else {
        modifiers.accelerator |= modifiers.ctrl;
        modifiers.ctrl = false;
    }
    modifiers
}

/// Stamp decoded physical modifiers with the same derived bit in native and
/// harness translation. An explicitly supplied virtual bit stays meaningful.
pub(crate) fn stamp_accelerator(mut modifiers: Modifiers, platform: Platform) -> Modifiers {
    modifiers.accelerator |= if platform.accelerator_is_command() {
        modifiers.cmd
    } else {
        modifiers.ctrl
    };
    modifiers
}

/// Keyboard accelerator for menu items, actions and buttons.
///
/// Composes the existing [`Modifiers`] + [`Key`] types from the OS-event
/// vocabulary — no new platform types.
///
/// `Display` renders for the running host ([`Platform::current`]): macOS
/// glyphs (`⌘X`, `⌘⇧Z`, `⌃⌥⇧F`) on macOS; on Windows and Linux, word
/// tokens joined with `+` (`Ctrl+X`; the Command/Super modifier is `Win`
/// on Windows and `Super` on Linux). [`Self::display_for`] renders for a
/// named platform.
///
/// # Example
///
/// ```
/// use openapp_platform::{Key, Modifiers, Shortcut};
///
/// let cut = Shortcut::new(Modifiers::CMD, Key::Character("X".to_string()));
/// assert_eq!(cut.display_for(openapp_geo::Platform::MacOs), "⌘X");
/// assert_eq!(cut.display_for(openapp_geo::Platform::Windows), "Win+X");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Shortcut {
    /// Modifier keys held alongside [`Self::key`].
    pub modifiers: Modifiers,
    /// The key whose press completes the shortcut.
    pub key: Key,
}

impl Shortcut {
    /// Construct a shortcut from a [`Modifiers`] mask + a [`Key`].
    ///
    /// The modifier mask follows the same bit-discipline as the rest of
    /// the platform layer — `Modifiers::CMD | Modifiers::SHIFT` for
    /// `Cmd+Shift+Z` (Redo on macOS), etc.
    pub fn new(modifiers: Modifiers, key: Key) -> Self {
        Self { modifiers, key }
    }
}

impl Shortcut {
    /// Match a decoded key chord for an explicit platform. Characters use the
    /// framework's case-insensitive shortcut convention; named keys are exact.
    pub fn matches(
        &self,
        key: &Key,
        modifiers: Modifiers,
        platform: Platform,
        mode: ModifierMatch,
    ) -> bool {
        let key_matches = match (&self.key, key) {
            (Key::Character(a), Key::Character(b)) => {
                a.eq_ignore_ascii_case(b)
                    || a.chars()
                        .flat_map(char::to_lowercase)
                        .eq(b.chars().flat_map(char::to_lowercase))
            }
            (a, b) => a == b,
        };
        key_matches && Self::modifiers_match(self.modifiers, modifiers, platform, mode)
    }

    /// The modifier portion of this same matcher, for command membership and
    /// navigation policies whose key arm has already selected the key.
    pub fn modifiers_match(
        wanted: Modifiers,
        held: Modifiers,
        platform: Platform,
        mode: ModifierMatch,
    ) -> bool {
        let wanted = canonical_modifiers(wanted, platform);
        let held = canonical_modifiers(held, platform);
        match mode {
            ModifierMatch::Exact => wanted == held,
            ModifierMatch::Superset => {
                (!wanted.shift || held.shift)
                    && (!wanted.ctrl || held.ctrl)
                    && (!wanted.alt || held.alt)
                    && (!wanted.cmd || held.cmd)
                    && (!wanted.accelerator || held.accelerator)
            }
        }
    }

    /// Whether the modifiers belong to the global accelerator class. A
    /// physical non-primary Control/Super shortcut is still a global chord.
    ///
    /// **The command-class guard door.** A widget key arm that must
    /// not treat a command chord as a plain key (Backspace, Space, Enter,
    /// typing) asks this with an explicit `platform` (widgets pass their
    /// pinnable navigation platform), never a hand-spelled
    /// `command() || ctrl`: `command()` folds only the platform's primary,
    /// so off macOS a Super chord read as a plain key.
    pub fn accelerator_class(modifiers: Modifiers, platform: Platform) -> bool {
        let normalized = canonical_modifiers(modifiers, platform);
        normalized.accelerator || normalized.ctrl || normalized.cmd
    }

    /// Whether `key` is a function-row key (`F1` to `F24`).
    pub fn function_key(key: &Key) -> bool {
        matches!(
            key,
            Key::F1
                | Key::F2
                | Key::F3
                | Key::F4
                | Key::F5
                | Key::F6
                | Key::F7
                | Key::F8
                | Key::F9
                | Key::F10
                | Key::F11
                | Key::F12
                | Key::F13
                | Key::F14
                | Key::F15
                | Key::F16
                | Key::F17
                | Key::F18
                | Key::F19
                | Key::F20
                | Key::F21
                | Key::F22
                | Key::F23
                | Key::F24
        )
    }

    /// Whether a key press of this chord is offered to a window's accelerator
    /// step, the one that runs menu rows and registered actions before the
    /// focused widget sees the key: the modifiers are accelerator-class
    /// ([`Self::accelerator_class`]), or the key is a function-row key
    /// ([`Self::function_key`]). Every other chord (a plain character, an
    /// Alt or Shift chord, a navigation key) goes to the focused widget and
    /// never runs a menu row or an action.
    ///
    /// The one definition of that tier: the runtime's dispatch and the
    /// shortcut inspection that reports what a key press would run both ask
    /// it.
    pub fn accelerator_tier(key: &Key, modifiers: Modifiers, platform: Platform) -> bool {
        Self::accelerator_class(modifiers, platform) || Self::function_key(key)
    }
}

impl Shortcut {
    /// Render for `platform`. macOS: the
    /// glyph form (`⌃⌥⇧⌘F`, `⌘←`), where the virtual accelerator renders as
    /// ⌘. Windows and Linux use word tokens joined with `+`: Ctrl, Alt,
    /// Shift, then Win (Windows) or Super (Linux), followed by the key.
    /// The virtual accelerator renders as Ctrl on both hosts.
    pub fn render(&self, platform: Platform, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match platform {
            Platform::MacOs => self.render_glyphs(f),
            _ => self.render_words(platform, f),
        }
    }

    /// [`Self::render`] into a `String` — what a menu row or tooltip shows on
    /// `platform`. `Display` is `display_for(Platform::current())`.
    pub fn display_for(&self, platform: Platform) -> String {
        struct For<'a>(&'a Shortcut, Platform);
        impl fmt::Display for For<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.render(self.1, f)
            }
        }
        For(self, platform).to_string()
    }

    fn render_glyphs(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.modifiers.ctrl {
            f.write_str("⌃")?;
        }
        if self.modifiers.alt {
            f.write_str("⌥")?;
        }
        if self.modifiers.shift {
            f.write_str("⇧")?;
        }
        if self.modifiers.cmd || self.modifiers.accelerator {
            f.write_str("⌘")?;
        }
        write_key_glyph(f, &self.key)
    }

    fn render_words(&self, platform: Platform, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut tokens: Vec<&str> = Vec::with_capacity(5);
        if self.modifiers.ctrl || self.modifiers.accelerator {
            tokens.push("Ctrl");
        }
        if self.modifiers.alt {
            tokens.push("Alt");
        }
        if self.modifiers.shift {
            tokens.push("Shift");
        }
        if self.modifiers.cmd {
            tokens.push(if platform == Platform::Linux {
                "Super"
            } else {
                "Win"
            });
        }
        for t in tokens {
            f.write_str(t)?;
            f.write_str("+")?;
        }
        write_key_word(f, &self.key, platform)
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.render(Platform::current(), f)
    }
}

/// Upper-case every char of a `Key::Character` payload ("⌘X", never "⌘x").
fn write_character(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    for ch in s.chars() {
        for upper in ch.to_uppercase() {
            f.write_str(&upper.to_string())?;
        }
    }
    Ok(())
}

/// The key half of the Windows / Linux word form.
fn write_key_word(f: &mut fmt::Formatter<'_>, key: &Key, platform: Platform) -> fmt::Result {
    match key {
        Key::Character(s) => write_character(f, s),
        Key::Space => f.write_str("Space"),
        Key::Tab => f.write_str("Tab"),
        Key::Enter => f.write_str("Enter"),
        Key::Backspace => f.write_str("Backspace"),
        Key::Delete => f.write_str("Del"),
        Key::ArrowLeft => f.write_str("Left"),
        Key::ArrowRight => f.write_str("Right"),
        Key::ArrowUp => f.write_str("Up"),
        Key::ArrowDown => f.write_str("Down"),
        Key::Home => f.write_str("Home"),
        Key::End => f.write_str("End"),
        Key::PageUp => f.write_str("PgUp"),
        Key::PageDown => f.write_str("PgDn"),
        Key::Escape => f.write_str("Esc"),
        Key::Insert => f.write_str("Ins"),
        Key::Shift => f.write_str("Shift"),
        Key::Ctrl => f.write_str("Ctrl"),
        Key::Alt => f.write_str("Alt"),
        Key::Meta => f.write_str(if platform == Platform::Linux {
            "Super"
        } else {
            "Win"
        }),
        Key::CapsLock => f.write_str("CapsLock"),
        // Every remaining key already renders as a word on macOS too
        // (F-keys, NumLock, PrintScreen, Named(..)).
        other => write_key_glyph(f, other),
    }
}

/// The key half of the macOS glyph form.
fn write_key_glyph(f: &mut fmt::Formatter<'_>, key: &Key) -> fmt::Result {
    match key {
        Key::Character(s) => write_character(f, s),
        Key::Space => f.write_str("Space"),
        Key::Tab => f.write_str("⇥"),
        Key::Enter => f.write_str("⏎"),
        Key::Backspace => f.write_str("⌫"),
        Key::Delete => f.write_str("⌦"),
        Key::ArrowLeft => f.write_str("←"),
        Key::ArrowRight => f.write_str("→"),
        Key::ArrowUp => f.write_str("↑"),
        Key::ArrowDown => f.write_str("↓"),
        Key::Home => f.write_str("↖"),
        Key::End => f.write_str("↘"),
        Key::PageUp => f.write_str("⇞"),
        Key::PageDown => f.write_str("⇟"),
        Key::Escape => f.write_str("⎋"),
        Key::Insert => f.write_str("Insert"),
        Key::F1 => f.write_str("F1"),
        Key::F2 => f.write_str("F2"),
        Key::F3 => f.write_str("F3"),
        Key::F4 => f.write_str("F4"),
        Key::F5 => f.write_str("F5"),
        Key::F6 => f.write_str("F6"),
        Key::F7 => f.write_str("F7"),
        Key::F8 => f.write_str("F8"),
        Key::F9 => f.write_str("F9"),
        Key::F10 => f.write_str("F10"),
        Key::F11 => f.write_str("F11"),
        Key::F12 => f.write_str("F12"),
        Key::F13 => f.write_str("F13"),
        Key::F14 => f.write_str("F14"),
        Key::F15 => f.write_str("F15"),
        Key::F16 => f.write_str("F16"),
        Key::F17 => f.write_str("F17"),
        Key::F18 => f.write_str("F18"),
        Key::F19 => f.write_str("F19"),
        Key::F20 => f.write_str("F20"),
        Key::F21 => f.write_str("F21"),
        Key::F22 => f.write_str("F22"),
        Key::F23 => f.write_str("F23"),
        Key::F24 => f.write_str("F24"),
        Key::Shift => f.write_str("⇧"),
        Key::Ctrl => f.write_str("⌃"),
        Key::Alt => f.write_str("⌥"),
        Key::Meta => f.write_str("⌘"),
        Key::CapsLock => f.write_str("⇪"),
        Key::NumLock => f.write_str("NumLock"),
        Key::ScrollLock => f.write_str("ScrollLock"),
        Key::PrintScreen => f.write_str("PrintScreen"),
        Key::Pause => f.write_str("Pause"),
        Key::ContextMenu => f.write_str("ContextMenu"),
        Key::Named(name) => f.write_str(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_x_renders_as_apple_symbol() {
        let s = Shortcut::new(Modifiers::CMD, Key::Character("X".to_string()));
        assert_eq!(s.display_for(Platform::MacOs), "⌘X");
    }

    #[test]
    fn cmd_shift_z_renders_in_canonical_order() {
        let mut mods = Modifiers::CMD;
        mods.shift = true;
        let s = Shortcut::new(mods, Key::Character("Z".to_string()));
        // macOS HIG ordering: ⌃⌥⇧⌘ — shift before cmd.
        assert_eq!(s.display_for(Platform::MacOs), "⇧⌘Z");
    }

    #[test]
    fn lowercase_character_renders_uppercase() {
        let s = Shortcut::new(Modifiers::CMD, Key::Character("a".to_string()));
        assert_eq!(s.display_for(Platform::MacOs), "⌘A");
    }

    #[test]
    fn ctrl_alt_shift_cmd_f_full_modifier_stack() {
        let mods = Modifiers {
            shift: true,
            ctrl: true,
            alt: true,
            cmd: true,
            accelerator: false,
        };
        let s = Shortcut::new(mods, Key::Character("F".to_string()));
        // Order is ctrl, alt, shift, cmd, then key.
        assert_eq!(s.display_for(Platform::MacOs), "⌃⌥⇧⌘F");
    }

    #[test]
    fn arrow_keys_render_as_arrows() {
        let s = Shortcut::new(Modifiers::CMD, Key::ArrowLeft);
        assert_eq!(s.display_for(Platform::MacOs), "⌘←");
    }

    /// Audit Rank 8: the portable ACCELERATOR bit must render as the concrete
    /// ⌘ glyph on macOS. Before the fix `fmt()` never read `.accelerator`, so
    /// a Shortcut built with `Modifiers::ACCELERATOR` (the spelling event.rs
    /// recommends) rendered a bare "X" — silently dropping the modifier.
    #[test]
    fn display_renders_accelerator_bit_as_command() {
        // ACCELERATOR alone (cmd clear, per its rustdoc) → ⌘.
        let s = Shortcut::new(Modifiers::ACCELERATOR, Key::Character("X".to_string()));
        assert_eq!(
            s.display_for(Platform::MacOs),
            "⌘X",
            "ACCELERATOR must render ⌘, not drop"
        );

        // A real held-⌘ event sets BOTH cmd and accelerator — render ⌘ once.
        let both = Modifiers {
            cmd: true,
            accelerator: true,
            ..Modifiers::NONE
        };
        let s2 = Shortcut::new(both, Key::Character("S".to_string()));
        assert_eq!(
            s2.display_for(Platform::MacOs),
            "⌘S",
            "cmd+accelerator must not double-render ⌘"
        );

        // Composes with other modifiers in HIG order (⇧ before ⌘).
        let s3 = Shortcut::new(
            Modifiers::ACCELERATOR | Modifiers::SHIFT,
            Key::Character("Z".to_string()),
        );
        assert_eq!(s3.display_for(Platform::MacOs), "⇧⌘Z");
    }

    /// Audit Rank 12c: the `write_key` glyph table (~50 `Key` arms) was
    /// almost entirely untested — only `Character` and `ArrowLeft` had any
    /// coverage. This pins the rendered glyph for EVERY arm of the `Key`
    /// enum so a silent table edit (wrong symbol, copy-paste F-key, dropped
    /// arm) breaks the build. Rendered with `Modifiers::NONE` so the
    /// assertion isolates the key glyph from the modifier prefix.
    ///
    /// Contract: `format!("{}", Shortcut::new(Modifiers::NONE, key))` equals
    /// the documented menu glyph for that key.
    #[test]
    fn write_key_renders_each_arm_glyph() {
        // (built key, expected rendered glyph). Owned `Key` values because
        // the enum is not `Copy` (it carries `String` payloads).
        type Case = (Key, &'static str);
        let cases: Vec<Case> = vec![
            // Whitespace / editing.
            (Key::Space, "Space"),
            (Key::Tab, "⇥"),
            (Key::Enter, "⏎"),
            (Key::Backspace, "⌫"),
            (Key::Delete, "⌦"),
            (Key::Escape, "⎋"),
            (Key::Insert, "Insert"),
            // Navigation — the four arrows + paging.
            (Key::ArrowLeft, "←"),
            (Key::ArrowRight, "→"),
            (Key::ArrowUp, "↑"),
            (Key::ArrowDown, "↓"),
            (Key::Home, "↖"),
            (Key::End, "↘"),
            (Key::PageUp, "⇞"),
            (Key::PageDown, "⇟"),
            // Function row F1..=F24 (the full range the enum carries).
            (Key::F1, "F1"),
            (Key::F2, "F2"),
            (Key::F3, "F3"),
            (Key::F4, "F4"),
            (Key::F5, "F5"),
            (Key::F6, "F6"),
            (Key::F7, "F7"),
            (Key::F8, "F8"),
            (Key::F9, "F9"),
            (Key::F10, "F10"),
            (Key::F11, "F11"),
            (Key::F12, "F12"),
            (Key::F13, "F13"),
            (Key::F14, "F14"),
            (Key::F15, "F15"),
            (Key::F16, "F16"),
            (Key::F17, "F17"),
            (Key::F18, "F18"),
            (Key::F19, "F19"),
            (Key::F20, "F20"),
            (Key::F21, "F21"),
            (Key::F22, "F22"),
            (Key::F23, "F23"),
            (Key::F24, "F24"),
            // Modifier-as-key (the bare modifier was pressed).
            (Key::Shift, "⇧"),
            (Key::Ctrl, "⌃"),
            (Key::Alt, "⌥"),
            (Key::Meta, "⌘"),
            // Lock keys.
            (Key::CapsLock, "⇪"),
            (Key::NumLock, "NumLock"),
            (Key::ScrollLock, "ScrollLock"),
            // Misc.
            (Key::PrintScreen, "PrintScreen"),
            (Key::Pause, "Pause"),
            (Key::ContextMenu, "ContextMenu"),
            // Named passthrough renders the raw platform identifier verbatim.
            (Key::Named("MediaPlayPause".to_string()), "MediaPlayPause"),
        ];

        for (key, expected) in cases {
            let rendered = Shortcut::new(Modifiers::NONE, key.clone()).display_for(Platform::MacOs);
            assert_eq!(
                rendered, expected,
                "Key::{key:?} should render as {expected:?}, got {rendered:?}"
            );
        }
    }

    /// Audit Rank 12c: `Key::Character` passthrough uppercases its payload
    /// (macOS convention — `⌘X`, never `⌘x`) including multi-byte and
    /// multi-char inputs. Rendered with `Modifiers::NONE` to isolate the
    /// key glyph. Complements the table test, which only spot-checks ASCII.
    #[test]
    fn write_key_character_passthrough_uppercases() {
        type Case = (&'static str, &'static str);
        let cases: [Case; 4] = [
            ("x", "X"),   // lowercase ASCII → uppercase.
            ("X", "X"),   // already-uppercase ASCII is preserved.
            ("é", "É"),   // multi-byte lowercase uppercases.
            ("ab", "AB"), // every char in a multi-char payload uppercases.
        ];
        for (input, expected) in cases {
            let s = Shortcut::new(Modifiers::NONE, Key::Character(input.to_string()));
            assert_eq!(
                s.display_for(Platform::MacOs),
                expected,
                "Character({input:?}) should render {expected:?}"
            );
        }
    }
}

/// **The six edit commands, decoded by ONE table.** Every widget, the
/// runtime's IME arms, the DevTools panes and the menu's Edit roles resolve
/// Undo / Redo / Cut / Copy / Paste / Select All through [`Self::from_key`];
/// no site spells the letters itself.
///
/// The table holds the canonical chord per command (the virtual accelerator,
/// rendered ⌘ on macOS and Ctrl elsewhere — the chord the menu's Edit roles
/// show and synthesize) plus decode aliases (accelerator+Y redoes on every
/// host). Decoding goes through [`Shortcut::matches`] with
/// [`ModifierMatch::Exact`]: letters are case-insensitive (⇧⌘Z arrives with a
/// `Z` payload), and an extra Alt or the other physical command key makes it
/// NOT an edit command (⌘⌥V is an app's Paste-and-Match-Style, ⌃⌘Z is not
/// Undo).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditCommand {
    /// Undo (⌘Z / Ctrl+Z).
    Undo,
    /// Redo (⇧⌘Z / Ctrl+Shift+Z; alias accelerator+Y).
    Redo,
    /// Cut (⌘X / Ctrl+X).
    Cut,
    /// Copy (⌘C / Ctrl+C).
    Copy,
    /// Paste (⌘V / Ctrl+V).
    Paste,
    /// Select All (⌘A / Ctrl+A).
    SelectAll,
}

impl EditCommand {
    /// Every command, in table order. A slice: its length is not API (A13).
    pub const fn all() -> &'static [EditCommand] {
        const ALL: &[EditCommand] = &[
            EditCommand::Undo,
            EditCommand::Redo,
            EditCommand::Cut,
            EditCommand::Copy,
            EditCommand::Paste,
            EditCommand::SelectAll,
        ];
        ALL
    }

    /// The one table: `(command, shift, letter)` over the virtual accelerator.
    /// The first row of a command is its canonical chord; later rows are
    /// decode aliases.
    const TABLE: [(EditCommand, bool, &'static str); 7] = [
        (Self::Undo, false, "z"),
        (Self::Redo, true, "z"),
        (Self::Cut, false, "x"),
        (Self::Copy, false, "c"),
        (Self::Paste, false, "v"),
        (Self::SelectAll, false, "a"),
        (Self::Redo, false, "y"),
    ];

    fn chord(shift: bool, letter: &str) -> Shortcut {
        let modifiers = if shift {
            Modifiers::ACCELERATOR | Modifiers::SHIFT
        } else {
            Modifiers::ACCELERATOR
        };
        Shortcut::new(modifiers, Key::Character(letter.to_string()))
    }

    /// The canonical chord, authored with the virtual accelerator (rendered
    /// ⌘ on macOS, Ctrl elsewhere).
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a command without its row in the canonical shortcut table.
    pub fn shortcut(self) -> Shortcut {
        let (_, shift, letter) = Self::TABLE
            .into_iter()
            .find(|(command, ..)| *command == self)
            .expect("every EditCommand has a canonical row");
        Self::chord(shift, letter)
    }

    /// Decode a key chord for an explicit platform: [`Shortcut::matches`]
    /// against every table row with [`ModifierMatch::Exact`].
    pub fn from_key(key: &Key, modifiers: Modifiers, platform: Platform) -> Option<Self> {
        if !matches!(key, Key::Character(_)) {
            return None;
        }
        Self::TABLE
            .into_iter()
            .find(|(_, shift, letter)| {
                Self::chord(*shift, letter).matches(key, modifiers, platform, ModifierMatch::Exact)
            })
            .map(|(command, ..)| command)
    }

    /// The `KeyDown` the platform translator would deliver for this command's
    /// canonical chord on `platform`: the virtual accelerator plus its concrete
    /// twin (⌘ on macOS, Ctrl elsewhere). The menu's Edit-role drain
    /// synthesizes edit commands through this, so it needs no host fork.
    pub fn key_down(self, platform: Platform) -> crate::event::UiEvent {
        let Shortcut { mut modifiers, key } = self.shortcut();
        if platform.accelerator_is_command() {
            modifiers.cmd = true;
        } else {
            modifiers.ctrl = true;
        }
        crate::event::UiEvent::KeyDown {
            key,
            modifiers,
            repeat: false,
        }
    }
}
