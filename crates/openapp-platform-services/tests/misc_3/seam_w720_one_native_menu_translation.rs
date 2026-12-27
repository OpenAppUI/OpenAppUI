//! **Card `w7-20` — one native menu translation: the TRANSLATION TABLE.**
//!
//! A [`MenuItem`] row means the same thing in the app's menu bar and in a
//! status item's (tray's) menu: the ONE translation
//! (`menu_spec::native_item_spec(&item)`) takes no host, and the ONE realizer
//! (`macos::menu_realize`) is the crate's only `NSMenuItem` construction
//! (the source arm below). The realized rows of both hosts are compared item
//! by item on the real main thread in `tests/native_menu_macos_smoke.rs`.
//!
//! This table pins what every item kind and every [`MenuRole`] CARRIES, on
//! every OS (no AppKit, no main thread) — the menu bar's reference rows, which
//! the tray lacked before this card. Each row is ONE line when it drifts:
//!
//! - D1 — a `Command` row's shortcut;
//! - D2 — a `Command` row's checkmark;
//! - D3 — the predefined edit roles' key equivalents (were missing in the tray);
//! - D4 — `Quit`: enabled, ⌘Q, the queued `request_quit()` (the tray's was
//!   disabled);
//! - D5 — the window roles on their nil-target selectors (the tray's were
//!   disabled);
//! - D6 — a dynamic submenu stays dynamic (the tray took an install-time
//!   snapshot; its liveness is the mock-backend tray leg in
//!   `seam_g108_submenu_dynamic`).
//!
//! The kind census reads `src/menu.rs`, so a new `MenuItem` variant or
//! `MenuRole` that the table does not probe is RED here too.

use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::commands::{register_action, ActionDef};
use openapp_platform_services::menu::{MenuDef, MenuItem, MenuRole};
use openapp_platform_services::{native_item_view_for_test, NativeItemView};
use openapp_signals::Signal;

const ROLES: [MenuRole; 10] = [
    MenuRole::Undo,
    MenuRole::Redo,
    MenuRole::Cut,
    MenuRole::Copy,
    MenuRole::Paste,
    MenuRole::SelectAll,
    MenuRole::CloseWindow,
    MenuRole::Minimize,
    MenuRole::Zoom,
    MenuRole::Quit,
];

/// The `MenuItem` variants the table probes (census against `src/menu.rs`).
const PROBED_KINDS: [&str; 7] = [
    "Action",
    "Separator",
    "Submenu",
    "Disabled",
    "Predefined",
    "Command",
    "SubmenuDynamic",
];

fn cmd(ch: &str) -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character(ch.into()))
}

/// The key equivalent as AppKit draws it (`⇧⌘z`), `—` for none.
fn key_equivalent(view: &NativeItemView) -> String {
    if view.key.is_empty() {
        return "—".into();
    }
    let m = view.mask;
    let mut out = String::new();
    for (on, glyph) in [
        (m.control, '⌃'),
        (m.option, '⌥'),
        (m.shift, '⇧'),
        (m.command, '⌘'),
    ] {
        if on {
            out.push(glyph);
        }
    }
    out + &view.key.escape_debug().to_string()
}

/// A row as the table states it: `key equivalent · enabled · checked · action
/// · submenu` (the title is the item's own words, read through `menu_word`).
fn row(view: &NativeItemView) -> String {
    if view.separator {
        return "separator".into();
    }
    format!(
        "{} · {} · {} · {} · {}",
        key_equivalent(view),
        if view.enabled { "enabled" } else { "disabled" },
        if view.checked { "checked" } else { "unchecked" },
        view.action,
        view.submenu.unwrap_or("no submenu"),
    )
}

/// The probes: `(name, item, the row it must carry)`.
fn probes() -> Vec<(String, MenuItem, &'static str)> {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .expect("reset after fixture teardown")
    };
    register_action(ActionDef::new("w720.keyed", "Save").shortcut(cmd("s")));
    register_action(ActionDef::new("w720.checked", "Show Ruler").checked_when(Signal::new(true)));
    let mut probes: Vec<(String, MenuItem, &'static str)> = vec![
        (
            "Action (shortcut, checked)".into(),
            MenuItem::item("Print", Some(cmd("p")), "u48.fixture.crates.openapp-platform-services.tests.misc_3.seam_w720_one_native_menu_translation.rs:96", openapp_signals::Event::new()).checked(Signal::new(true)),
            "⌘p · enabled · checked · keyed · no submenu",
        ),
        ("Separator".into(), MenuItem::separator(), "separator"),
        (
            "Submenu".into(),
            MenuItem::submenu(MenuDef::new("File", vec![MenuItem::separator()])),
            "— · enabled · unchecked · none · static",
        ),
        (
            "Disabled".into(),
            MenuItem::disabled("Nothing here"),
            "— · disabled · unchecked · none · no submenu",
        ),
        (
            "Command, unresolved id".into(),
            MenuItem::command("w720.missing"),
            "— · disabled · unchecked · none · no submenu",
        ),
        (
            "D1 Command with a shortcut".into(),
            MenuItem::command("w720.keyed"),
            "⌘s · enabled · unchecked · command:w720.keyed · no submenu",
        ),
        (
            "D2 Command with a checkmark".into(),
            MenuItem::command("w720.checked"),
            "— · enabled · checked · command:w720.checked · no submenu",
        ),
        (
            "D6 SubmenuDynamic".into(),
            MenuItem::submenu_dynamic(
                "Open Recent",
                Signal::new_shared_payload(vec![MenuItem::separator()]),
            ),
            "— · enabled · unchecked · none · dynamic",
        ),
    ];
    for (role, want) in [
        (
            MenuRole::Undo,
            "⌘z · enabled · unchecked · role:Undo · no submenu",
        ),
        (
            MenuRole::Redo,
            "⇧⌘z · enabled · unchecked · role:Redo · no submenu",
        ),
        (
            MenuRole::Cut,
            "⌘x · enabled · unchecked · role:Cut · no submenu",
        ),
        (
            MenuRole::Copy,
            "⌘c · enabled · unchecked · role:Copy · no submenu",
        ),
        (
            MenuRole::Paste,
            "⌘v · enabled · unchecked · role:Paste · no submenu",
        ),
        (
            MenuRole::SelectAll,
            "⌘a · enabled · unchecked · role:SelectAll · no submenu",
        ),
        (
            MenuRole::Quit,
            "⌘q · enabled · unchecked · role:Quit · no submenu",
        ),
        (
            MenuRole::CloseWindow,
            "⌘w · enabled · unchecked · selector:PerformClose · no submenu",
        ),
        (
            MenuRole::Minimize,
            "⌘m · enabled · unchecked · selector:PerformMiniaturize · no submenu",
        ),
        (
            MenuRole::Zoom,
            "— · enabled · unchecked · selector:PerformZoom · no submenu",
        ),
    ] {
        let tag = match role {
            MenuRole::Quit => "D4",
            MenuRole::CloseWindow | MenuRole::Minimize | MenuRole::Zoom => "D5",
            _ => "D3",
        };
        probes.push((
            format!("{tag} Predefined {role:?}"),
            MenuItem::predefined(role),
            want,
        ));
    }
    probes
}

/// **The translation table** — every item kind carries the menu bar's
/// reference row, in every host. No host difference remains (a comparison of
/// one translation with itself is vacuous), so the table pins the reference
/// rows and the realized hosts are compared in the main-thread smoke.
#[test]
fn every_item_kind_reads_the_same_in_the_menu_bar_and_the_tray() {
    let mut lines = Vec::new();
    for (name, item, want) in probes() {
        let got = row(&native_item_view_for_test(&item));
        if got != want {
            lines.push(format!("{name} — carries `{got}`, must carry `{want}`"));
        }
    }
    assert!(
        lines.is_empty(),
        "w7-20: a MenuItem kind translates to the wrong native row (one line per probe):\n{}",
        lines.join("\n")
    );
}

/// The table covers every predefined role (a role added to `ROLES` without a
/// pinned row would be silently unprobed).
#[test]
fn every_predefined_role_has_a_pinned_row() {
    let pinned: Vec<String> = probes()
        .into_iter()
        .filter_map(|(name, _, _)| {
            name.split_once("Predefined ")
                .map(|(_, role)| role.to_string())
        })
        .collect();
    let mut roles: Vec<String> = ROLES.iter().map(|r| format!("{r:?}")).collect();
    let mut pinned = pinned;
    pinned.sort();
    roles.sort();
    assert_eq!(
        pinned, roles,
        "w7-20: every MenuRole has ONE pinned row in the translation table"
    );
}

/// The kind census: the table probes every `MenuItem` variant and every
/// `MenuRole` declared in `src/menu.rs`.
#[test]
fn the_table_probes_every_item_kind_and_every_role() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/menu.rs"))
        .expect("read src/menu.rs");
    let variants = |enum_decl: &str| -> Vec<String> {
        let start = src
            .find(enum_decl)
            .unwrap_or_else(|| panic!("{enum_decl} not found"));
        let body = &src[start..];
        let body = &body[body.find('{').unwrap() + 1..];
        let mut depth = 0usize;
        let mut end = 0;
        for (i, c) in body.char_indices() {
            match c {
                '{' | '(' => depth += 1,
                '}' | ')' if depth > 0 => depth -= 1,
                '}' => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        let mut depth = 0usize;
        for line in openapp_test_source::walk::lex(&body[..end])
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
        {
            let t = line.trim();
            if depth == 0 && !t.starts_with('#') {
                let name: String = t
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if name.chars().next().is_some_and(|c| c.is_uppercase()) {
                    out.push(name);
                }
            }
            for c in t.chars() {
                match c {
                    '{' | '(' => depth += 1,
                    '}' | ')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
            }
        }
        out
    };
    let kinds = variants("pub enum MenuItem");
    let roles = variants("pub enum MenuRole");
    let mut probed_kinds: Vec<String> = PROBED_KINDS.iter().map(|s| s.to_string()).collect();
    let mut probed_roles: Vec<String> = ROLES.iter().map(|r| format!("{r:?}")).collect();
    let (mut kinds, mut roles) = (kinds, roles);
    for v in [&mut kinds, &mut roles, &mut probed_kinds, &mut probed_roles] {
        v.sort();
    }
    assert_eq!(
        kinds, probed_kinds,
        "w7-20: a MenuItem kind the parity table does not probe"
    );
    assert_eq!(
        roles, probed_roles,
        "w7-20: a MenuRole the parity table does not probe"
    );
}

/// Every `.rs` file under `dir`, recursively.
fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

/// A file's code with comment lines dropped (prose cannot green or red it).
fn code_of(path: &std::path::Path) -> String {
    openapp_test_source::walk::lex(
        &std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display())),
    )
    .expect("source-presence input must lex")
    .without_comments()
    .lines()
    .collect::<Vec<_>>()
    .join("\n")
}

/// **The source arm (ruling Q5).** The crate constructs `NSMenuItem`s at
/// exactly ONE site — the realizer (`src/macos/menu_realize.rs`) — and no
/// native file (`src/macos/**`, `src/status_item/macos.rs`) translates a
/// `MenuItem` itself: no `match` over it, no variant pattern. The translation
/// is `menu_spec::native_item_spec`; the native side only realizes specs.
#[test]
fn one_nsmenuitem_construction_site_and_no_native_menuitem_match() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    files.sort();
    let rel = |p: &std::path::Path| {
        p.strip_prefix(&src)
            .unwrap()
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    };

    let mut sites = Vec::new();
    for file in &files {
        let n = code_of(file).matches("NSMenuItem::new(").count();
        if n > 0 {
            sites.push(format!("{} ×{n}", rel(file)));
        }
    }
    assert_eq!(
        sites,
        vec!["macos/menu_realize.rs ×1".to_string()],
        "w7-20: the crate must construct NSMenuItems at exactly ONE site, the realizer"
    );
    // The card's arm: a row's key equivalent, mask and state are SET in one
    // module too.
    for setter in [
        ".setKeyEquivalent(",
        ".setKeyEquivalentModifierMask(",
        ".setState(",
    ] {
        let modules: Vec<String> = files
            .iter()
            .filter(|f| code_of(f).contains(setter))
            .map(|f| rel(f))
            .collect();
        assert_eq!(
            modules,
            vec!["macos/menu_realize.rs".to_string()],
            "w7-20: `{setter}` must appear in ONE module of the crate, the realizer"
        );
    }

    const VARIANTS: [&str; 7] = [
        "MenuItem::Action",
        "MenuItem::Separator",
        "MenuItem::Submenu(",
        "MenuItem::Disabled",
        "MenuItem::Predefined",
        "MenuItem::Command",
        "MenuItem::SubmenuDynamic",
    ];
    let mut native_translations = Vec::new();
    for file in &files {
        let r = rel(file);
        if !(r.starts_with("macos/") || r == "status_item/macos.rs") {
            continue;
        }
        let code = code_of(file);
        for needle in VARIANTS.iter().copied().chain(["match item"]) {
            if code.contains(needle) {
                native_translations.push(format!("{r}: `{needle}`"));
            }
        }
    }
    assert!(
        native_translations.is_empty(),
        "w7-20: a native file translates a MenuItem itself (the one translation is \
         menu_spec::native_item_spec):\n{}",
        native_translations.join("\n")
    );
}
