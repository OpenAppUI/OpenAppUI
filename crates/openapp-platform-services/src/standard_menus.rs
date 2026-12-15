//! `standard_menu_bar()` — the batteries-included menu bar (menu
//! buildout Tier 1, 2026-07-06).
//!
//! Every desktop app carries the same File/Edit/Window skeleton; no app
//! should hand-assemble Undo/Redo/Cut/Copy/Paste again. This builder
//! produces a [`MenuDef`] prefilled with the standard menus — every
//! standard item a framework-routed [`MenuItem::Predefined`]
//! ([`MenuRole`]) — and lets the app extend or add menus fluently:
//!
//! ```ignore
//! let menu = standard_menu_bar()
//!     .file(|f| f.command("app.new-note"))
//!     .menu("Notes", |m| m.command("app.archive"))
//!     .build();
//! WidgetApp::new(body).with_menu_bar(menu).menu_bar_presentation(MenuBarPresentation::Native);
//! ```
//!
//! # The standard skeleton
//!
//! - **File** — the app's custom items first (HIG: New/Open live at the
//!   top), then Close Window; off macOS, Quit uses Ctrl+Q.
//! - **Edit** — Undo ⌘Z, Redo ⇧⌘Z, ─, Cut ⌘X, Copy ⌘C, Paste ⌘V,
//!   Select All ⌘A; custom items append after a separator.
//! - custom menus (in declaration order) between Edit and Window.
//! - **Window** — Minimize ⌘M, Zoom; custom items append.
//! - **Help** — off macOS includes About; macOS includes this menu when
//!   the application supplies help items. About and Preferences require
//!   registered ActionIds and remain disabled until registered and enabled.
//!
//! The def is policy-agnostic: under `menu_bar_presentation(Native)` the
//! synthesized application menu is prepended by the NSMenu backend and
//! window roles ride real AppKit selectors; under the in-canvas default
//! the same def renders in the drawn strip. The widget drain routes window
//! roles to the platform window operations.

use crate::commands::ActionId;
use crate::menu::{MenuDef, MenuItem, MenuRole};
use crate::menu_words::{menu_word, MenuWord};

/// Entry point — see the [module docs](self) for the produced skeleton.
pub fn standard_menu_bar() -> StandardMenuBar {
    StandardMenuBar::default()
}

/// Builder for the standard menu bar. Construct via
/// [`standard_menu_bar()`]; finish with [`Self::build`].
#[derive(Default)]
pub struct StandardMenuBar {
    file_items: Vec<MenuItem>,
    edit_items: Vec<MenuItem>,
    window_items: Vec<MenuItem>,
    help_items: Vec<MenuItem>,
    custom_menus: Vec<MenuDef>,
    about: Option<ActionId>,
    preferences: Option<ActionId>,
}

impl StandardMenuBar {
    /// Supply the application's About action for the off-macOS Help menu.
    /// Without a registered, enabled action the standard row is disabled.
    pub fn about(mut self, id: impl Into<ActionId>) -> Self {
        self.about = Some(id.into());
        self
    }

    /// Supply the application's Preferences action for the off-macOS Edit menu.
    /// Without a registered, enabled action the standard row is disabled.
    pub fn preferences(mut self, id: impl Into<ActionId>) -> Self {
        self.preferences = Some(id.into());
        self
    }

    /// Add items to the **File** menu (placed ABOVE the standard
    /// separator + Close Window block, per HIG ordering).
    pub fn file(mut self, f: impl FnOnce(MenuSection) -> MenuSection) -> Self {
        self.file_items.extend(f(MenuSection::new()).items);
        self
    }

    /// Add items to the **Edit** menu (placed BELOW the standard
    /// Undo/Redo/Cut/Copy/Paste/Select All block, after a separator).
    pub fn edit(mut self, f: impl FnOnce(MenuSection) -> MenuSection) -> Self {
        self.edit_items.extend(f(MenuSection::new()).items);
        self
    }

    /// Add items to the **Window** menu (below Minimize/Zoom).
    pub fn window(mut self, f: impl FnOnce(MenuSection) -> MenuSection) -> Self {
        self.window_items.extend(f(MenuSection::new()).items);
        self
    }

    /// Add items to the **Help** menu. The Help menu only exists when
    /// this adds at least one item.
    pub fn help(mut self, f: impl FnOnce(MenuSection) -> MenuSection) -> Self {
        self.help_items.extend(f(MenuSection::new()).items);
        self
    }

    /// Add a custom top-level menu (rendered between Edit and Window,
    /// in declaration order).
    pub fn menu(
        mut self,
        label: impl Into<openapp_signals::MaybeSignal<String>>,
        f: impl FnOnce(MenuSection) -> MenuSection,
    ) -> Self {
        self.custom_menus
            .push(MenuDef::new(label, f(MenuSection::new()).items));
        self
    }

    /// Assemble the final [`MenuDef`].
    pub fn build(self) -> MenuDef {
        self.build_for(openapp_geo::Platform::current())
    }

    fn build_for(self, platform: openapp_geo::Platform) -> MenuDef {
        let mut top: Vec<MenuItem> = Vec::new();

        // File — custom first, then sep + Close Window.
        let mut file = self.file_items;
        if !file.is_empty() {
            file.push(MenuItem::separator());
        }
        file.push(MenuItem::predefined(MenuRole::CloseWindow));
        if platform != openapp_geo::Platform::MacOs {
            file.push(MenuItem::separator());
            file.push(MenuItem::predefined(MenuRole::Quit));
        }
        top.push(MenuItem::submenu(MenuDef::new(
            standard_label(MenuWord::File),
            file,
        )));

        // Edit — the standard block, then sep + custom.
        let mut edit = vec![
            MenuItem::predefined(MenuRole::Undo),
            MenuItem::predefined(MenuRole::Redo),
            MenuItem::separator(),
            MenuItem::predefined(MenuRole::Cut),
            MenuItem::predefined(MenuRole::Copy),
            MenuItem::predefined(MenuRole::Paste),
            MenuItem::predefined(MenuRole::SelectAll),
        ];
        if !self.edit_items.is_empty() {
            edit.push(MenuItem::separator());
            edit.extend(self.edit_items);
        }
        if platform != openapp_geo::Platform::MacOs {
            edit.push(MenuItem::separator());
            let label = standard_label(MenuWord::Preferences);
            edit.push(match self.preferences {
                Some(id) => MenuItem::command(id),
                None => MenuItem::disabled(label),
            });
        }
        top.push(MenuItem::submenu(MenuDef::new(
            standard_label(MenuWord::Edit),
            edit,
        )));

        // Custom menus between Edit and Window.
        for def in self.custom_menus {
            top.push(MenuItem::submenu(def));
        }

        // Window — Minimize/Zoom, then custom.
        let mut window = vec![
            MenuItem::predefined(MenuRole::Minimize),
            MenuItem::predefined(MenuRole::Zoom),
        ];
        if !self.window_items.is_empty() {
            window.push(MenuItem::separator());
            window.extend(self.window_items);
        }
        top.push(MenuItem::submenu(MenuDef::new(
            standard_label(MenuWord::Window),
            window,
        )));

        // Help — only when populated.
        let mut help = self.help_items;
        if platform != openapp_geo::Platform::MacOs {
            if !help.is_empty() {
                help.push(MenuItem::separator());
            }
            let label = standard_label(MenuWord::About);
            help.push(match self.about {
                Some(id) => MenuItem::command(id),
                None => MenuItem::disabled(label),
            });
        }
        if !help.is_empty() {
            top.push(MenuItem::submenu(MenuDef::new(
                standard_label(MenuWord::Help),
                help,
            )));
        }

        MenuDef::new("Main", top)
    }
}

/// A standard menu's live title: the word in the active
/// language, read where it is shown (the strip's paint, the native menu's
/// re-install effect).
fn standard_label(word: MenuWord) -> openapp_signals::MaybeSignal<String> {
    openapp_signals::MaybeSignal::computed(move || menu_word(&word))
}

/// Fluent item collector handed to the [`StandardMenuBar`] section
/// closures.
#[derive(Default)]
pub struct MenuSection {
    items: Vec<MenuItem>,
}

impl MenuSection {
    fn new() -> Self {
        Self::default()
    }

    /// Append a pre-built [`MenuItem`] — the escape hatch for
    /// predefined roles, reactive `enabled_when`/`checked` items,
    /// disabled labels, and nested submenus.
    pub fn item(mut self, item: MenuItem) -> Self {
        self.items.push(item);
        self
    }

    /// Append a REGISTRY-RESOLVED row (Tier 3a): title/shortcut/enabled
    /// come from the [`crate::commands`] registration for `id`, and
    /// selection fires [`crate::commands::run_action`]. Define the
    /// action once; reference it here (and, in the Tier 3b follow-on,
    /// from the command palette).
    pub fn command(mut self, id: impl Into<crate::commands::ActionId>) -> Self {
        self.items.push(MenuItem::command(id));
        self
    }

    /// Append a separator.
    pub fn separator(mut self) -> Self {
        self.items.push(MenuItem::separator());
        self
    }

    /// Append a nested submenu.
    pub fn submenu(mut self, def: MenuDef) -> Self {
        self.items.push(MenuItem::submenu(def));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_standard_actions_quit_and_application_callbacks() {
        let seen = std::rc::Rc::new(std::cell::Cell::new(false));
        let sink = seen.clone();
        let def = standard_menu_bar()
            .about({
                let __u48_id = crate::commands::ActionId::from(
                    "u48.fixture.crates.openapp-platform-services.src.standard_menus.rs:266",
                );
                crate::commands::register_action(crate::commands::ActionDef::new(
                    __u48_id.clone(),
                    "About",
                ))
                .listen(move |_| sink.set(true));
                __u48_id
            })
            .build_for(openapp_geo::Platform::Linux);
        assert_eq!(labels(&def), vec!["File", "Edit", "Window", "Help"]);
        let MenuItem::Submenu(file) = &def.items[0] else {
            panic!()
        };
        assert!(matches!(
            file.items.last(),
            Some(MenuItem::Predefined(MenuRole::Quit))
        ));
        assert_eq!(
            MenuRole::Quit
                .shortcut()
                .unwrap()
                .display_for(openapp_geo::Platform::Linux),
            "Ctrl+Q"
        );
        let MenuItem::Submenu(help) = def.items.last().unwrap() else {
            panic!()
        };
        assert!(matches!(help.items.last(), Some(MenuItem::Command { .. })));
        assert!(help.items.last().unwrap().activate());
        openapp_signals::SignalRuntime::flush();
        assert!(seen.get());
    }

    fn labels(def: &MenuDef) -> Vec<String> {
        def.items
            .iter()
            .filter_map(|i| match i {
                MenuItem::Submenu(d) => Some(d.label.peek()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn default_skeleton_is_file_edit_window() {
        let def = standard_menu_bar().build_for(openapp_geo::Platform::MacOs);
        assert_eq!(labels(&def), vec!["File", "Edit", "Window"]);
        // File = just Close Window (no leading separator when the app
        // adds nothing).
        let MenuItem::Submenu(file) = &def.items[0] else {
            panic!()
        };
        assert_eq!(file.items.len(), 1);
        assert!(matches!(
            file.items[0],
            MenuItem::Predefined(MenuRole::CloseWindow)
        ));
        // Edit = the 7-item standard block.
        let MenuItem::Submenu(edit) = &def.items[1] else {
            panic!()
        };
        assert_eq!(edit.items.len(), 7);
        assert!(matches!(
            edit.items[0],
            MenuItem::Predefined(MenuRole::Undo)
        ));
        assert!(matches!(edit.items[2], MenuItem::Separator));
        assert!(matches!(
            edit.items[6],
            MenuItem::Predefined(MenuRole::SelectAll)
        ));
    }

    #[test]
    fn custom_file_items_sit_above_close_window() {
        let def = standard_menu_bar()
            .file(|f| {
                f.item(crate::menu::MenuItem::item(
                    "New Note",
                    None,
                    "u48.fixture.crates.openapp-platform-services.src.standard_menus.rs:336",
                    openapp_signals::Event::new(),
                ))
            })
            .build_for(openapp_geo::Platform::MacOs);
        let MenuItem::Submenu(file) = &def.items[0] else {
            panic!()
        };
        assert_eq!(file.items.len(), 3); // New Note, sep, Close Window
        assert!(
            matches!(&file.items[0], MenuItem::Action { label, .. } if label.peek() == "New Note")
        );
        assert!(matches!(file.items[1], MenuItem::Separator));
        assert!(matches!(
            file.items[2],
            MenuItem::Predefined(MenuRole::CloseWindow)
        ));
    }

    #[test]
    fn custom_menus_land_between_edit_and_window_and_help_only_when_populated() {
        let def = standard_menu_bar()
            .menu("Notes", |m| {
                m.item(crate::menu::MenuItem::item(
                    "Archive",
                    None,
                    "u48.fixture.crates.openapp-platform-services.src.standard_menus.rs:353",
                    openapp_signals::Event::new(),
                ))
            })
            .help(|h| {
                h.item(crate::menu::MenuItem::item(
                    "Manual",
                    None,
                    "u48.fixture.crates.openapp-platform-services.src.standard_menus.rs:354",
                    openapp_signals::Event::new(),
                ))
            })
            .build_for(openapp_geo::Platform::MacOs);
        assert_eq!(
            labels(&def),
            vec!["File", "Edit", "Notes", "Window", "Help"]
        );
    }
}
