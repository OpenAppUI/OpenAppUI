//! **The ONE native menu translation.**
//!
//! A [`MenuItem`] becomes a native menu row in two hosts — the app's menu bar
//! and a status item's (tray's) menu. What the row CARRIES (its title, its
//! key equivalent and modifier mask, enabled, checked, what it does, its
//! submenu) is decided HERE, once, by a pure function compiled on every OS:
//! [`native_item_spec`]. The macOS backend realizes a spec into an
//! `NSMenuItem` in one place (`macos::menu_realize::Realizer::item`). The two
//! hosts translate identically, so the translation takes no host: a host
//! difference, if one ever returns, is a parameter added with its first reader
//! — never a second body. The realized rows of both hosts are compared item by
//! item on the real main thread (`tests/native_menu_macos_smoke.rs`).
//!
//! The synthesized application menu ([`app_menu_specs`]) and the native
//! context menu (`macos::context_menu`) build their rows as [`NativeItemSpec`]s
//! too, so every native row in the crate goes through the one realizer.
//!
//! Pure: no AppKit, no main thread — so the parity of the two hosts is a
//! plain test (`native_item_view_for_test`).

// The complete native descriptor is also compiled for portable parity tests.
// Its callbacks and AppKit application-menu fields are realized only on macOS;
// the portable view observes their kinds without executing native actions.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use openapp_platform::{Key, Shortcut};

use crate::commands::ActionId;
use crate::menu::{MenuDef, MenuItem, MenuRole};

/// A key equivalent's modifier mask, portable (the backend maps it to
/// `NSEventModifierFlags`). AppKit's rule: the mask is ALWAYS set explicitly
/// (an `NSMenuItem` defaults to Command).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyMask {
    /// Command (⌘).
    pub command: bool,
    /// Shift (⇧).
    pub shift: bool,
    /// Option (⌥).
    pub option: bool,
    /// Control (⌃).
    pub control: bool,
}

/// A stock responder-chain selector (nil target → the key window / app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NativeSelector {
    /// `orderFrontStandardAboutPanel:` (the application menu's About).
    OrderFrontStandardAboutPanel,
    /// `hide:` (the application menu's Hide).
    Hide,
    /// `hideOtherApplications:`.
    HideOtherApplications,
    /// `unhideAllApplications:`.
    UnhideAllApplications,
    /// `performClose:`.
    PerformClose,
    /// `performMiniaturize:`.
    PerformMiniaturize,
    /// `performZoom:`.
    PerformZoom,
}

/// What a native row does when chosen.
#[derive(Clone)]
pub(crate) enum NativeAction {
    /// Nothing (a disabled or label-only row).
    None,
    /// Fire the keyed row through its typed event, rechecking current gates.
    Keyed(MenuItem),
    /// The native context tracking loop queues this data for the existing dispatch drain.
    DeferredKeyed(MenuItem),
    /// Run a registered command (re-checks its gate at click time).
    RunCommand(ActionId),
    /// Queue a predefined role for the widget layer's drain.
    Role(MenuRole),
    /// A stock responder-chain selector.
    Selector(NativeSelector),
}

/// A row's submenu.
#[derive(Clone)]
pub(crate) enum NativeSubmenu {
    /// A static submenu: its rows translate in the same host.
    Static(MenuDef),
    /// A dynamic submenu (`MenuItem::SubmenuDynamic`), read through the one
    /// reader `MenuItem::submenu_dynamic_items`. LIVE in every host: the
    /// menu bar keeps one rebuild effect per submenu; a tray / status item's
    /// menu follows its rows through the installed item's re-install effect
    /// (`crate::menu::follow_menu`).
    Dynamic(MenuItem),
    /// Rows built as specs already (the synthesized application menu).
    Rows(Vec<NativeItemSpec>),
}

/// Everything a native row carries.
#[derive(Clone)]
pub(crate) struct NativeItemSpec {
    pub(crate) separator: bool,
    pub(crate) title: String,
    pub(crate) key: String,
    pub(crate) mask: KeyMask,
    pub(crate) enabled: bool,
    pub(crate) checked: bool,
    pub(crate) checkable: bool,
    pub(crate) shortcut: Option<Shortcut>,
    pub(crate) action: NativeAction,
    pub(crate) submenu: Option<NativeSubmenu>,
}

impl NativeItemSpec {
    pub(crate) fn row(title: String) -> Self {
        Self {
            separator: false,
            title,
            key: String::new(),
            mask: KeyMask::default(),
            enabled: true,
            checked: false,
            checkable: false,
            shortcut: None,
            action: NativeAction::None,
            submenu: None,
        }
    }

    pub(crate) fn with_shortcut(mut self, shortcut: Option<&Shortcut>) -> Self {
        let (key, mask) = shortcut.map(key_equivalent).unwrap_or_default();
        self.shortcut = shortcut.cloned();
        self.key = key;
        self.mask = mask;
        self
    }
}

/// **The one translation** of a [`MenuItem`] into what its native row
/// carries — in the menu bar and in a tray alike. Reads the item's reactive
/// state (labels, enabled, checked), so a host's re-install effect that calls it
/// subscribes.
pub(crate) fn native_item_spec(item: &MenuItem) -> NativeItemSpec {
    match item {
        MenuItem::Action {
            label, shortcut, ..
        } => {
            let mut spec = NativeItemSpec::row(label.get()).with_shortcut(shortcut.as_ref());
            spec.enabled = item.is_enabled();
            spec.checked = item.is_checked();
            spec.checkable = matches!(
                item,
                MenuItem::Action {
                    checked: Some(_),
                    ..
                }
            );
            spec.action = NativeAction::Keyed(item.clone());
            spec
        }
        MenuItem::Separator => NativeItemSpec {
            separator: true,
            ..NativeItemSpec::row(String::new())
        },
        MenuItem::Submenu(def) => {
            let mut spec = NativeItemSpec::row(def.label.get());
            spec.submenu = Some(NativeSubmenu::Static(def.clone()));
            spec
        }
        MenuItem::SubmenuDynamic { title, .. } => {
            let mut spec = NativeItemSpec::row(title.get());
            spec.submenu = Some(NativeSubmenu::Dynamic(item.clone()));
            spec
        }
        MenuItem::Disabled { label } => NativeItemSpec {
            enabled: false,
            ..NativeItemSpec::row(label.get())
        },
        MenuItem::Command { id, .. } => match crate::commands::action(id) {
            Some(def) => {
                // Resolved at TRANSLATION time (a re-install effect running
                // this subscribes to the action's enabled / checked / title);
                // `run_action` re-checks the gate at click time. G92: the
                // `side_opening` flag is ignored on the native path.
                let mut spec =
                    NativeItemSpec::row(def.title.get()).with_shortcut(def.shortcut.as_ref());
                spec.enabled = def.is_enabled();
                spec.checked = def.is_checked();
                spec.checkable = def.checked_when.is_some();
                spec.action = NativeAction::RunCommand(id.clone());
                spec
            }
            None => {
                // Unresolved id: visible-but-disabled + traced (no silent
                // breakage; a late registration resolves on the next install).
                let id_str = id.to_string();
                openapp_trace::event!("menu::command::unresolved", "id" => id_str.as_str());
                NativeItemSpec {
                    enabled: false,
                    ..NativeItemSpec::row(format!("⟨{id}⟩"))
                }
            }
        },
        MenuItem::Predefined(role) => predefined_spec(*role),
    }
}

/// A predefined role's row. Edit roles and `Quit` QUEUE the role for the
/// widget layer's drain (`dispatch_menu_role`): edit roles synthesize the
/// keystroke into the focused widget, `Quit` resolves to the framework's
/// graceful `request_quit()` (CLASS E / G98 — never AppKit's `terminate:`).
/// Window roles ride the stock nil-target responder-chain selectors. Every
/// row claims its role's canonical key equivalent, in every host.
fn predefined_spec(role: MenuRole) -> NativeItemSpec {
    let action = match role {
        MenuRole::Undo
        | MenuRole::Redo
        | MenuRole::Cut
        | MenuRole::Copy
        | MenuRole::Paste
        | MenuRole::SelectAll
        | MenuRole::Quit => NativeAction::Role(role),
        MenuRole::CloseWindow => NativeAction::Selector(NativeSelector::PerformClose),
        MenuRole::Minimize => NativeAction::Selector(NativeSelector::PerformMiniaturize),
        MenuRole::Zoom => NativeAction::Selector(NativeSelector::PerformZoom),
    };
    NativeItemSpec {
        action,
        ..NativeItemSpec::row(role.label()).with_shortcut(role.shortcut().as_ref())
    }
}

/// The synthesized application menu's rows (macOS's reserved bold app-name
/// slot): About, Hide, Hide Others, Show All, Quit. macOS supplies no titles —
/// every word goes through the one door (`menu_word`). Quit is
/// the predefined `Quit` role's row re-titled "Quit <App>": the same queued
/// `request_quit()` with ⌘Q.
pub(crate) fn app_menu_specs(app: &str) -> Vec<NativeItemSpec> {
    use crate::menu_words::{menu_word, MenuWord};
    let selector =
        |title: String, selector: NativeSelector, key: &str, mask: KeyMask| NativeItemSpec {
            key: key.to_string(),
            mask,
            action: NativeAction::Selector(selector),
            ..NativeItemSpec::row(title)
        };
    let cmd = KeyMask {
        command: true,
        ..KeyMask::default()
    };
    let separator = NativeItemSpec {
        separator: true,
        ..NativeItemSpec::row(String::new())
    };
    vec![
        selector(
            menu_word(&MenuWord::AppAbout {
                app: app.to_string(),
            }),
            NativeSelector::OrderFrontStandardAboutPanel,
            "",
            KeyMask::default(),
        ),
        separator.clone(),
        selector(
            menu_word(&MenuWord::AppHide {
                app: app.to_string(),
            }),
            NativeSelector::Hide,
            "h",
            cmd,
        ),
        selector(
            menu_word(&MenuWord::AppHideOthers),
            NativeSelector::HideOtherApplications,
            "h",
            KeyMask {
                option: true,
                ..cmd
            },
        ),
        selector(
            menu_word(&MenuWord::AppShowAll),
            NativeSelector::UnhideAllApplications,
            "",
            KeyMask::default(),
        ),
        separator,
        NativeItemSpec {
            title: menu_word(&MenuWord::AppQuit {
                app: app.to_string(),
            }),
            ..predefined_spec(MenuRole::Quit)
        },
    ]
}

/// The application menu's bar entry: titled with the app name, its rows
/// [`app_menu_specs`].
pub(crate) fn app_menu_entry_spec(app: &str) -> NativeItemSpec {
    NativeItemSpec {
        submenu: Some(NativeSubmenu::Rows(app_menu_specs(app))),
        ..NativeItemSpec::row(app.to_string())
    }
}

/// Translate a [`Shortcut`] into the native key-equivalent pair: the BARE key
/// string and the explicit modifier mask.
///
/// The key equivalent is the plain lowercase character, or the Unicode
/// function-key code point from `NSEvent.h` for named keys (arrows U+F700..,
/// F-keys U+F704.., forward-delete U+F728, …). An UPPERCASE character would
/// implicitly add Shift, so the key is lowercased and Shift rides in the mask.
/// [`openapp_platform::Modifiers`]' virtual `accelerator` bit is Command here
/// (this translation is the macOS native menu's). A key with no equivalent
/// yields an empty string: the row shows no shortcut and nothing routes.
pub(crate) fn key_equivalent(shortcut: &Shortcut) -> (String, KeyMask) {
    const UP: char = '\u{F700}';
    const DOWN: char = '\u{F701}';
    const LEFT: char = '\u{F702}';
    const RIGHT: char = '\u{F703}';
    const F1: u32 = 0xF704; // NSF1FunctionKey; F2..F24 are consecutive.
    const HOME: char = '\u{F729}';
    const END: char = '\u{F72B}';
    const PAGE_UP: char = '\u{F72C}';
    const PAGE_DOWN: char = '\u{F72D}';
    const FORWARD_DELETE: char = '\u{F728}';
    const INSERT: char = '\u{F727}';

    let f_key = |n: u32| -> String {
        char::from_u32(F1 + (n - 1))
            .map(String::from)
            .unwrap_or_default()
    };

    let key = match &shortcut.key {
        Key::Character(s) => s.to_lowercase(),
        Key::Space => " ".to_string(),
        Key::Tab => "\t".to_string(),
        Key::Enter => "\r".to_string(),
        // NSBackspaceCharacter (0x08) — the Delete-backward key.
        Key::Backspace => "\u{8}".to_string(),
        Key::Delete => FORWARD_DELETE.to_string(),
        Key::ArrowLeft => LEFT.to_string(),
        Key::ArrowRight => RIGHT.to_string(),
        Key::ArrowUp => UP.to_string(),
        Key::ArrowDown => DOWN.to_string(),
        Key::Home => HOME.to_string(),
        Key::End => END.to_string(),
        Key::PageUp => PAGE_UP.to_string(),
        Key::PageDown => PAGE_DOWN.to_string(),
        Key::Escape => "\u{1b}".to_string(),
        Key::Insert => INSERT.to_string(),
        Key::F1 => f_key(1),
        Key::F2 => f_key(2),
        Key::F3 => f_key(3),
        Key::F4 => f_key(4),
        Key::F5 => f_key(5),
        Key::F6 => f_key(6),
        Key::F7 => f_key(7),
        Key::F8 => f_key(8),
        Key::F9 => f_key(9),
        Key::F10 => f_key(10),
        Key::F11 => f_key(11),
        Key::F12 => f_key(12),
        Key::F13 => f_key(13),
        Key::F14 => f_key(14),
        Key::F15 => f_key(15),
        Key::F16 => f_key(16),
        Key::F17 => f_key(17),
        Key::F18 => f_key(18),
        Key::F19 => f_key(19),
        Key::F20 => f_key(20),
        Key::F21 => f_key(21),
        Key::F22 => f_key(22),
        Key::F23 => f_key(23),
        Key::F24 => f_key(24),
        // Modifier keys / unknown future variants: no equivalent.
        _ => String::new(),
    };
    let m = &shortcut.modifiers;
    let mask = KeyMask {
        // The concrete Command bit, or the virtual accelerator bit resolved to
        // Command (only when no concrete primary-modifier bit says otherwise).
        command: m.cmd || (m.accelerator && !m.ctrl),
        shift: m.shift,
        option: m.alt,
        control: m.ctrl,
    };
    (key, mask)
}

/// **Test support** — what a native row carries, as plain
/// data: the translation table pins it per item kind without AppKit or the
/// main thread.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeItemView {
    pub separator: bool,
    pub title: String,
    pub key: String,
    pub mask: KeyMask,
    pub enabled: bool,
    pub checked: bool,
    /// `none` / `keyed` / `deferred-keyed` / `command:<id>` / `role:<Role>` / `selector:<Selector>`.
    pub action: String,
    /// `None`, `static`, `dynamic`, `rows`.
    pub submenu: Option<&'static str>,
}

/// See [`NativeItemView`].
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn native_item_view_for_test(item: &MenuItem) -> NativeItemView {
    let spec = native_item_spec(item);
    NativeItemView {
        separator: spec.separator,
        title: spec.title,
        key: spec.key,
        mask: spec.mask,
        enabled: spec.enabled,
        checked: spec.checked,
        action: match &spec.action {
            NativeAction::None => "none".into(),
            NativeAction::Keyed(_) => "keyed".into(),
            NativeAction::DeferredKeyed(_) => "deferred-keyed".into(),
            NativeAction::RunCommand(id) => format!("command:{id}"),
            NativeAction::Role(role) => format!("role:{role:?}"),
            NativeAction::Selector(selector) => format!("selector:{selector:?}"),
        },
        submenu: spec.submenu.as_ref().map(|s| match s {
            NativeSubmenu::Static(_) => "static",
            NativeSubmenu::Dynamic(_) => "dynamic",
            NativeSubmenu::Rows(_) => "rows",
        }),
    }
}

/// Encode the single ampersand-markup grammar in a backend's mnemonic syntax.
/// Command, predefined and dynamic titles use the same grammar as authored rows.
pub(crate) fn native_label(title: &str, marker: Option<char>) -> String {
    let parsed = crate::mnemonic::parse(title);
    let mut output = String::new();
    for (byte, c) in parsed.text.char_indices() {
        if let Some(marker) = marker {
            if parsed.mnemonic.is_some_and(|(_, at)| at == byte) {
                output.push(marker);
            }
            if c == marker {
                output.push(marker);
            }
        }
        output.push(if c == '\t' { ' ' } else { c });
    }
    output
}
/// Shared admission limits: 32 submenu levels, 512 total rows, no NUL labels.
pub(crate) struct MenuBounds {
    remaining: usize,
}
impl MenuBounds {
    pub(crate) fn new() -> Self {
        Self { remaining: 512 }
    }
    pub(crate) fn admit(
        &mut self,
        title: &str,
        depth: usize,
    ) -> Result<(), openapp_platform::PlatformError> {
        let error = |message: &str| openapp_platform::PlatformError::MenuCreation {
            message: message.into(),
        };
        if depth > 32 {
            return Err(error("native menu exceeds 32 levels"));
        }
        if self.remaining == 0 {
            return Err(error("native menu exceeds 512 rows"));
        }
        if title.contains('\0') {
            return Err(error("native menu label contains NUL"));
        }
        self.remaining -= 1;
        Ok(())
    }
}
pub(crate) fn validate_menu(items: &[MenuItem]) -> Result<(), openapp_platform::PlatformError> {
    fn walk(
        items: &[MenuItem],
        depth: usize,
        bounds: &mut MenuBounds,
    ) -> Result<(), openapp_platform::PlatformError> {
        for item in items {
            let spec = native_item_spec(item);
            bounds.admit(&spec.title, depth)?;
            match spec.submenu {
                Some(NativeSubmenu::Static(def)) => walk(&def.items, depth + 1, bounds)?,
                Some(NativeSubmenu::Dynamic(item)) => walk(
                    &item.submenu_dynamic_items().unwrap_or_default(),
                    depth + 1,
                    bounds,
                )?,
                Some(NativeSubmenu::Rows(_)) | None => {}
            }
        }
        Ok(())
    }
    walk(items, 0, &mut MenuBounds::new())
}
pub(crate) fn validate_context_menu(
    items: &[crate::NativeContextItem],
) -> Result<(), openapp_platform::PlatformError> {
    let mut bounds = MenuBounds::new();
    for item in items {
        bounds.admit(&item.label, 0)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use openapp_platform::{Key, Modifiers, Shortcut};

    use super::{key_equivalent, KeyMask};

    fn cmd() -> Modifiers {
        Modifiers::NONE.with_cmd(true).with_accelerator(true)
    }

    const COMMAND: KeyMask = KeyMask {
        command: true,
        shift: false,
        option: false,
        control: false,
    };

    #[test]
    fn character_lowercases_and_carries_shift_in_the_mask() {
        // Cmd+Shift+Z (Redo): the key equivalent must be the LOWERCASE "z" —
        // an uppercase equivalent implicitly adds Shift a second time in
        // AppKit — with Shift carried explicitly in the mask.
        let mut mods = cmd();
        mods.shift = true;
        let (key, mask) = key_equivalent(&Shortcut::new(mods, Key::Character("Z".into())));
        assert_eq!(key, "z");
        assert_eq!(
            mask,
            KeyMask {
                shift: true,
                ..COMMAND
            }
        );
    }

    #[test]
    fn named_keys_map_to_nsevent_function_code_points() {
        let (key, _) = key_equivalent(&Shortcut::new(cmd(), Key::ArrowLeft));
        assert_eq!(key, "\u{F702}");
        let (key, _) = key_equivalent(&Shortcut::new(cmd(), Key::F5));
        assert_eq!(key, "\u{F708}"); // NSF1FunctionKey + 4
        let (key, _) = key_equivalent(&Shortcut::new(cmd(), Key::Delete));
        assert_eq!(key, "\u{F728}"); // forward delete
        let (key, _) = key_equivalent(&Shortcut::new(cmd(), Key::Enter));
        assert_eq!(key, "\r");
    }

    #[test]
    fn plain_key_yields_empty_mask_not_the_appkit_command_default() {
        // A bare-key shortcut must produce an EMPTY mask; the realizer sets it
        // explicitly to override NSMenuItem's Command default.
        let (key, mask) = key_equivalent(&Shortcut::new(
            Modifiers::default(),
            Key::Character("p".into()),
        ));
        assert_eq!(key, "p");
        assert_eq!(mask, KeyMask::default());
    }

    #[test]
    fn virtual_accelerator_resolves_to_command_on_macos() {
        // A Shortcut authored with ONLY the virtual accelerator bit (portable
        // code) must still land on Command here.
        let mods = Modifiers::NONE.with_accelerator(true);
        let (_, mask) = key_equivalent(&Shortcut::new(mods, Key::Character("s".into())));
        assert_eq!(mask, COMMAND);
    }

    #[test]
    fn ctrl_maps_to_control_not_command() {
        // Ctrl+X: the concrete ctrl bit (accelerator ALSO set, as the non-mac
        // translation layer does) must NOT be promoted to Command — the author
        // asked for Control.
        let mods = Modifiers::NONE.with_ctrl(true).with_accelerator(true);
        let (_, mask) = key_equivalent(&Shortcut::new(mods, Key::Character("x".into())));
        assert_eq!(
            mask,
            KeyMask {
                control: true,
                ..KeyMask::default()
            }
        );
    }
}
