//! **Uninstalled, the platform menus' words are English** (card `w5-164`).
//!
//! The words of the platform menus come from the word source the umbrella's
//! `openapp::install_default_factories` installs (the framework catalog's
//! `menu-*` words). Without it — a bare `openapp_widget::WidgetApp` app, a
//! platform-services-only consumer, this test binary — every word must
//! degrade VISIBLY: the English source word, never a key literal and never
//! nothing.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_platform_services::{menu_word, standard_menu_bar, MenuItem, MenuRole, MenuWord};

const ROLES: [(MenuRole, &str); 10] = [
    (MenuRole::Undo, "Undo"),
    (MenuRole::Redo, "Redo"),
    (MenuRole::Cut, "Cut"),
    (MenuRole::Copy, "Copy"),
    (MenuRole::Paste, "Paste"),
    (MenuRole::SelectAll, "Select All"),
    (MenuRole::CloseWindow, "Close Window"),
    (MenuRole::Minimize, "Minimize"),
    (MenuRole::Zoom, "Zoom"),
    (MenuRole::Quit, "Quit"),
];

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=behavioural; mechanism=with no menu-word source installed every platform-menu word (the ten MenuRole labels, File / Edit / Window / Help through standard_menu_bar, the five macOS application-menu words through menu_word) is its English source word — never a key literal (menu-*), never empty
#[test]
fn uninstalled_every_menu_word_is_its_english_word() {
    let mut problems = Vec::new();
    for (role, en) in ROLES {
        if role.label() != en {
            problems.push(format!(
                "{role:?}.label() = {:?}, want {en:?}",
                role.label()
            ));
        }
    }
    let app = "Notes".to_owned();
    let words = [
        (MenuWord::File, "File".to_owned()),
        (MenuWord::Edit, "Edit".to_owned()),
        (MenuWord::Window, "Window".to_owned()),
        (MenuWord::Help, "Help".to_owned()),
        (
            MenuWord::AppAbout { app: app.clone() },
            "About Notes".to_owned(),
        ),
        (
            MenuWord::AppHide { app: app.clone() },
            "Hide Notes".to_owned(),
        ),
        (MenuWord::AppHideOthers, "Hide Others".to_owned()),
        (MenuWord::AppShowAll, "Show All".to_owned()),
        (MenuWord::AppQuit { app }, "Quit Notes".to_owned()),
    ];
    for (word, en) in words {
        let got = menu_word(&word);
        if got != en || got.is_empty() || got.starts_with("menu-") {
            problems.push(format!("menu_word({word:?}) = {got:?}, want {en:?}"));
        }
    }
    let bar = standard_menu_bar().help(|h| h.item(openapp_platform_services::MenuItem::item("Guide", None, "u48.fixture.crates.openapp-platform-services.tests.misc_1.behav_w5164_uninstalled_menu_words_are_english.rs:56", openapp_signals::Event::new()))).build();
    let tops: Vec<String> = bar
        .items
        .iter()
        .filter_map(|item| match item {
            MenuItem::Submenu(def) => Some(def.label.peek()),
            _ => None,
        })
        .collect();
    if tops != ["File", "Edit", "Window", "Help"] {
        problems.push(format!("the standard menus are titled {tops:?}, want [\"File\", \"Edit\", \"Window\", \"Help\"]"));
    }
    assert!(
        problems.is_empty(),
        "[w5-164 fallback] {} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}
