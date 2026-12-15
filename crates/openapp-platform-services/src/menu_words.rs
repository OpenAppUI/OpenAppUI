//! **The platform menus' words**.
//!
//! macOS supplies NO titles for the predefined menu roles: every word of the
//! platform menus is ours — the ten [`MenuRole`] rows (Undo … Quit), the
//! standard menus' top level (File / Edit / Window / Help, see
//! [`standard_menu_bar`](crate::standard_menu_bar)) and the synthesized macOS
//! application menu (About {app}, Hide {app}, Hide Others, Show All,
//! Quit {app}). Each is a [`MenuWord`], and every reader titles a menu through
//! ONE door, [`menu_word`].
//!
//! # Where the words come from
//!
//! This crate keeps only the English source words (the fallback) and each
//! word's catalog key. The translations live in the framework catalog every
//! app already layers (`openapp-widgets/i18n/<tag>/widgets.ftl`, keys
//! `menu-*`); openapp-widgets resolves them, and the umbrella's
//! `openapp::install_default_factories` installs that resolver here through
//! [`install_menu_word_source`]. Reads stay tracked: the resolver's lookup
//! reads the live strings locale, so a reader inside a reactive scope (the
//! menu bar's re-install effect, the in-canvas strip's paint, a tray's
//! re-install effect) follows a live language change.
//!
//! **Uninstalled, the words are English** — a bare `openapp_widget::WidgetApp`
//! app (one that skips the umbrella bootstrap) gets "Undo", "File",
//! "Quit {app}". The words never degrade to a key literal or to nothing: a
//! source answer that is empty falls back to the English word too.

use std::sync::OnceLock;

use crate::menu::MenuRole;

/// One word of the platform menus.
///
/// `#[non_exhaustive]`: a new word is a non-breaking addition — it carries
/// its own catalog key and English word here, so a resolver needs no arm for it.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MenuWord {
    /// Explanation that another command receives this shortcut.
    ShortcutShadowed,
    /// Explanation that a shortcut belongs to the focused editor.
    ShortcutFocusedEditor,
    /// Explanation that no key press runs the command through this shortcut.
    ShortcutUnavailable,
    /// A predefined row's title ([`MenuRole::label`]).
    Role(MenuRole),
    /// The standard **File** menu.
    File,
    /// The standard **Edit** menu.
    Edit,
    /// The standard **Window** menu.
    Window,
    /// The standard **Help** menu.
    Help,
    /// The off-macOS application's About row.
    About,
    /// The off-macOS application's Preferences row.
    Preferences,
    /// The macOS application menu's "About {app}".
    AppAbout {
        /// The application's display name.
        app: String,
    },
    /// The macOS application menu's "Hide {app}".
    AppHide {
        /// The application's display name.
        app: String,
    },
    /// The macOS application menu's "Hide Others".
    AppHideOthers,
    /// The macOS application menu's "Show All".
    AppShowAll,
    /// The macOS application menu's "Quit {app}".
    AppQuit {
        /// The application's display name.
        app: String,
    },
}

impl MenuWord {
    /// The word's key in the framework catalog (`menu-*`).
    pub fn key(&self) -> &'static str {
        match self {
            Self::ShortcutShadowed => "menu-shortcut-shadowed",
            Self::ShortcutFocusedEditor => "menu-shortcut-focused-editor",
            Self::ShortcutUnavailable => "menu-shortcut-unavailable",
            Self::Role(role) => match role {
                MenuRole::Undo => "menu-undo",
                MenuRole::Redo => "menu-redo",
                MenuRole::Cut => "menu-cut",
                MenuRole::Copy => "menu-copy",
                MenuRole::Paste => "menu-paste",
                MenuRole::SelectAll => "menu-select-all",
                MenuRole::CloseWindow => "menu-close-window",
                MenuRole::Minimize => "menu-minimize",
                MenuRole::Zoom => "menu-zoom",
                MenuRole::Quit => "menu-quit",
            },
            Self::File => "menu-file",
            Self::Edit => "menu-edit",
            Self::Window => "menu-window",
            Self::Help => "menu-help",
            Self::About => "menu-about",
            Self::Preferences => "menu-preferences",
            Self::AppAbout { .. } => "menu-app-about",
            Self::AppHide { .. } => "menu-app-hide",
            Self::AppHideOthers => "menu-app-hide-others",
            Self::AppShowAll => "menu-app-show-all",
            Self::AppQuit { .. } => "menu-app-quit",
        }
    }

    /// The application name the word carries (the catalog's `$app`), if any.
    pub fn app(&self) -> Option<&str> {
        match self {
            Self::AppAbout { app } | Self::AppHide { app } | Self::AppQuit { app } => Some(app),
            _ => None,
        }
    }

    /// The English source word — the fallback [`menu_word`] answers with when
    /// no source is installed (or the source answers nothing).
    pub fn english(&self) -> String {
        match self {
            Self::ShortcutShadowed => "Shortcut shadowed".to_owned(),
            Self::ShortcutFocusedEditor => "Focused editor".to_owned(),
            Self::ShortcutUnavailable => "Shortcut unavailable".to_owned(),
            Self::Role(role) => match role {
                MenuRole::Undo => "Undo",
                MenuRole::Redo => "Redo",
                MenuRole::Cut => "Cut",
                MenuRole::Copy => "Copy",
                MenuRole::Paste => "Paste",
                MenuRole::SelectAll => "Select All",
                MenuRole::CloseWindow => "Close Window",
                MenuRole::Minimize => "Minimize",
                MenuRole::Zoom => "Zoom",
                MenuRole::Quit => "Quit",
            }
            .to_owned(),
            Self::File => "File".to_owned(),
            Self::Edit => "Edit".to_owned(),
            Self::Window => "Window".to_owned(),
            Self::Help => "Help".to_owned(),
            Self::About => "About".to_owned(),
            Self::Preferences => "Preferences…".to_owned(),
            Self::AppAbout { app } => format!("About {app}"),
            Self::AppHide { app } => format!("Hide {app}"),
            Self::AppHideOthers => "Hide Others".to_owned(),
            Self::AppShowAll => "Show All".to_owned(),
            Self::AppQuit { app } => format!("Quit {app}"),
        }
    }
}

/// A source of translated menu words (installed by
/// [`install_menu_word_source`]).
pub type MenuWordSource = fn(&MenuWord) -> String;

static SOURCE: OnceLock<MenuWordSource> = OnceLock::new();

/// Install the process's menu-word source. First install wins (the umbrella's
/// `openapp::install_default_factories` is the installer, as for the other
/// default factories); returns `false` when a source was already installed.
pub fn install_menu_word_source(source: MenuWordSource) -> bool {
    SOURCE.set(source).is_ok()
}

/// **The one door every platform-menu reader titles through.** The installed
/// source's word, or — uninstalled, or when the source answers nothing — the
/// English word ([`MenuWord::english`]). Called inside a reactive scope, the
/// installed source subscribes it to the live strings locale.
pub fn menu_word(word: &MenuWord) -> String {
    match SOURCE.get().map(|source| source(word)) {
        Some(text) if !text.is_empty() => text,
        _ => word.english(),
    }
}
