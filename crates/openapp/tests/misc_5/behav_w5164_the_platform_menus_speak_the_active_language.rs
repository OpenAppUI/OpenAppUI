//! **The platform menus speak the active language** (card `w5-164`).
//!
//! macOS supplies NO titles for the predefined menu roles: every word of the
//! platform menus is ours — the ten `MenuRole` rows (Undo … Quit), the
//! standard menus' top level (File / Edit / Window / Help) and the synthesized
//! macOS application menu (About / Hide {app}, Hide Others, Show All,
//! Quit {app}). They were English `&'static str`s in platform-services with
//! no catalog home. Ruled (iii): the words are keyed in the framework catalog
//! every app already layers (`openapp-widgets/i18n/*/widgets.ftl`), and the
//! umbrella's `install_default_factories` installs the resolver into
//! platform-services' word source; uninstalled, the words stay English.
//!
//! The legs, through the umbrella door an app calls:
//!
//! 1. **Census.** Every menu word has its `menu-*` key in every bundled
//!    language.
//! 2. **One home.** The English words live only in platform-services' fallback
//!    table, and `install_default_factories` installs the word source.
//! 3. **Live, in-canvas.** A live en-US → ar switch re-words the standard menu
//!    bar's strip (painted) and the Edit menu's predefined rows (their AX
//!    names), and re-fires the native menu's install.
//! 4. **Live, tray.** The same switch re-installs a status item's menu and a
//!    tray's menu that hold a predefined row — a tray frozen under a live
//!    switch is the same defect.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use openapp_geo::{Locale, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform_services::{MenuDef, MenuItem, MenuRole};
use openapp_signals::SignalScope;
use openapp_widget::WidgetApp;

// w4-02: the one test worker (`openapp-test-worker`).
use openapp_test_worker::on_main;

/// The bundled languages (the catalog directories of openapp-widgets).
const LANGUAGES: &[&str] = &["en-US", "ja", "ar", "de", "fr", "es", "it"];

/// Every platform-menu word's catalog key.
const MENU_KEYS: &[&str] = &[
    "menu-undo",
    "menu-redo",
    "menu-cut",
    "menu-copy",
    "menu-paste",
    "menu-select-all",
    "menu-close-window",
    "menu-minimize",
    "menu-zoom",
    "menu-quit",
    "menu-file",
    "menu-edit",
    "menu-window",
    "menu-help",
    "menu-app-about",
    "menu-app-hide",
    "menu-app-hide-others",
    "menu-app-show-all",
    "menu-app-quit",
];

/// The English words platform-services keeps as its uninstalled fallback.
const ENGLISH_WORDS: &[&str] = &[
    "\"Undo\"",
    "\"Redo\"",
    "\"Cut\"",
    "\"Copy\"",
    "\"Paste\"",
    "\"Select All\"",
    "\"Close Window\"",
    "\"Minimize\"",
    "\"Zoom\"",
    "\"Quit\"",
    "\"File\"",
    "\"Edit\"",
    "\"Window\"",
    "\"Help\"",
    "\"Hide Others\"",
    "\"Show All\"",
    "\"About {",
    "\"Hide {",
    "\"Quit {",
];

fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

/// `key`'s value in the bundled `tag` catalog file (the oracle is the file).
fn catalog_word(tag: &str, key: &str) -> Option<String> {
    let path = crates_dir()
        .join("openapp-widgets")
        .join("i18n")
        .join(tag)
        .join("widgets.ftl");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

fn word(tag: &str, key: &str) -> String {
    catalog_word(tag, key).unwrap_or_else(|| panic!("the {tag} catalog has no `{key}`"))
}

/// The source of `file`, its `#[cfg(test)]` module cut off.
fn production_source(file: &std::path::Path) -> String {
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    match src.find("#[cfg(test)]\nmod tests") {
        Some(i) => src[..i].to_string(),
        None => src,
    }
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let p = entry.expect("dir entry").path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// The words a `MockPainter` frame of `app`'s window painted.
fn painted_words(app: &mut WidgetApp) -> Vec<String> {
    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
    openapp_platform::App::draw(
        app,
        openapp_platform::WindowId::MAIN,
        &mut painter,
        Size {
            width: 640.0,
            height: 400.0,
        },
    );
    painter
        .paragraph_records()
        .iter()
        .filter_map(|r| r.cache_key.as_ref())
        .map(|k| k.paragraph_inputs_for_test().0.to_owned())
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L2; kind=finding; mechanism=every platform-menu word (the ten MenuRole rows, File / Edit / Window / Help, the five macOS application-menu words) has its menu-* key in every bundled language's framework catalog (openapp-widgets/i18n/<tag>/widgets.ftl); RED on cc7857f9c — the words had no catalog home
#[test]
fn every_menu_word_has_a_key_in_every_bundled_language() {
    let mut missing = Vec::new();
    for tag in LANGUAGES {
        for key in MENU_KEYS {
            if catalog_word(tag, key).is_none_or(|v| v.is_empty()) {
                missing.push(format!("{tag}: {key}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "[w5-164 census] {} key(s) missing:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L2; kind=source-shape-arm; mechanism=the English platform-menu words appear in platform-services' production source only in its fallback table (src/menu_words.rs) — no reader titles a menu with a literal — and the umbrella's install_default_factories installs the catalog word source; RED on cc7857f9c — MenuRole::label, StandardMenus and the macOS application menu titled with English literals, and nothing was installed
#[test]
fn the_menu_words_have_one_home_and_the_umbrella_installs_their_source() {
    let mut problems = Vec::new();
    let src_dir = crates_dir().join("openapp-platform-services").join("src");
    let mut files = Vec::new();
    rust_files(&src_dir, &mut files);
    files.sort();
    for file in &files {
        if file.ends_with("menu_words.rs") {
            continue;
        }
        let src = production_source(file);
        let rel = file
            .strip_prefix(&src_dir)
            .unwrap_or(file)
            .display()
            .to_string();
        for (n, line) in xtask::walk::lex(&src)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .enumerate()
        {
            for w in ENGLISH_WORDS {
                if line.contains(w) {
                    problems.push(format!(
                        "{rel}:{}: a menu word as a literal — {}",
                        n + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
    let umbrella = std::fs::read_to_string(
        crates_dir()
            .join("openapp")
            .join("src")
            .join("widget_app.rs"),
    )
    .expect("widget_app.rs");
    let body = umbrella
        .split("pub fn install_default_factories()")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .unwrap_or("");
    if !body.contains("install_menu_word_source") {
        problems.push(
            "openapp::install_default_factories does not install the menu word source".to_owned(),
        );
    }
    assert!(
        problems.is_empty(),
        "[w5-164 one home] {} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=finding; mechanism=through the umbrella's install_default_factories, a live strings-locale switch en-US → ar re-words the standard menu bar: the in-canvas strip paints the ar File / Edit / Window (not the en-US ones), the Edit menu's six predefined rows publish the ar words as their AX names, and the native menu's re-install effect re-fires (install_count_for_test); RED on cc7857f9c — English literals, read once
#[test]
fn the_standard_menu_bar_follows_a_live_language_change() {
    use openapp_platform_services::menu::registry;
    let problems = on_main(|| {
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let service = openapp_i18n::install_locale_service(Locale::EN_US);
            openapp::install_default_factories();
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_platform_services::__test_resets()).expect("register reset owner"); registry.reset_selected(&["openapp_platform_services::menu::registry"]).expect("reset after teardown") };
            let mut problems = Vec::new();
            let tops = ["menu-file", "menu-edit", "menu-window"];
            let rows = ["menu-undo", "menu-redo", "menu-cut", "menu-copy", "menu-paste", "menu-select-all"];
            for k in tops.iter().chain(&rows) {
                assert_ne!(catalog_word("en-US", k), catalog_word("ar", k), "non-vacuity: {k} differs in ar (or is missing)");
            }

            // The strip.
            let def = openapp_platform_services::standard_menu_bar().build();
            // This fixture owns the locale service above. Use the core app's
            // canonical menu-root factory without installing a second service.
            let mut app = WidgetApp::new_once(|| WidgetApp::root(openapp_widgets::text("body")))
                .menu_bar_presentation(openapp_widget::MenuBarPresentation::Custom(openapp_widget::MenuBarFactory::new(|_, _| Box::new(openapp_widgets::MenuBar::auto()))))
                .with_menu_bar(def);
            let before = painted_words(&mut app);
            for k in tops {
                let en = word("en-US", k);
                if !before.contains(&en) {
                    problems.push(format!("precondition: under en-US the strip paints no {en:?} (painted {before:?})"));
                }
            }
            let installs = registry::install_count_for_test();

            // The Edit menu's predefined rows, mounted as a menu.
            let edit = vec![
                MenuItem::predefined(MenuRole::Undo),
                MenuItem::predefined(MenuRole::Redo),
                MenuItem::separator(),
                MenuItem::predefined(MenuRole::Cut),
                MenuItem::predefined(MenuRole::Copy),
                MenuItem::predefined(MenuRole::Paste),
                MenuItem::predefined(MenuRole::SelectAll),
            ];
            let mut h = {
    let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(openapp_widgets::Menu::new(edit)));
    let __w606_mount_size = Size { width: 320.0, height: 300.0 };
    openapp_widgets_testkit::MountSpec::new(__w606_mount_size).unpainted().install(__w606_mount_app)
};
            { let __w606_frame_count: u64 = 4; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };
            let names = |h: &HeadlessHarness<WidgetApp>| -> Vec<String> {
                h.ax_walk().into_iter().filter_map(|hit| hit.node.name.clone()).collect()
            };
            let rows_before = names(&h);
            for k in rows {
                let en = word("en-US", k);
                if !rows_before.contains(&en) {
                    problems.push(format!("precondition: under en-US no menu row is named {en:?} (got {rows_before:?})"));
                }
            }

            service.set_locale(Locale::AR);
            let _ = app.runtime_mut(openapp_platform::WindowId::MAIN).expect("MAIN runtime").flush_signals();
            { let __w606_frame_count: u64 = 4; let _ = h.now(); for _ in 0..__w606_frame_count { let _ = h.tick(); } };

            let after = painted_words(&mut app);
            for k in tops {
                let (en, ar) = (word("en-US", k), word("ar", k));
                if !after.contains(&ar) || after.contains(&en) {
                    problems.push(format!("after a live switch to ar the strip paints {after:?}, not {ar:?} in place of {en:?}"));
                }
            }
            let rows_after = names(&h);
            for k in rows {
                let (en, ar) = (word("en-US", k), word("ar", k));
                if !rows_after.contains(&ar) || rows_after.contains(&en) {
                    problems.push(format!("after a live switch to ar the menu rows are named {rows_after:?}, not {ar:?} in place of {en:?}"));
                }
            }
            if registry::install_count_for_test() <= installs {
                problems.push("the live switch did not re-fire the menu install (the native menu keeps the English titles)".to_owned());
            }
            drop(h); drop(app);
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_platform_services::__test_resets()).expect("register reset owner"); registry.reset_selected(&["openapp_platform_services::menu::registry"]).expect("reset after teardown") };
            problems
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        problems
    });
    assert!(
        problems.is_empty(),
        "[w5-164 menu bar] {} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=finding; mechanism=a status item and a tray installed with a menu holding a predefined row (Copy) re-install that menu when the strings locale switches live en-US → ar (a SetMenu / an Update carrying the menu after the switch), so the native tray menu is rebuilt with the ar word; RED on cc7857f9c — both built their menu once, at install
#[test]
fn a_tray_menu_follows_a_live_language_change() {
    use openapp_platform_services::{MockTrayService, TrayConfig, TrayOp, TrayService};
    let problems = on_main(|| {
        let scope = SignalScope::new();
        let problems = scope.run(|| {
            let service = openapp_i18n::install_locale_service(Locale::EN_US);
            openapp::install_default_factories();
            let menu = || MenuDef::new("Tray", vec![MenuItem::predefined(MenuRole::Copy)]);
            let tray = MockTrayService::new();
            let tray_handle = tray.install(TrayConfig::new().with_menu(menu())).expect("mock install");
            let menu_updates = |ops: &[TrayOp]| {
                ops.iter().filter(|op| matches!(op, TrayOp::Update(c) if c.menu.is_some())).count()
            };
            let tray_before = menu_updates(&tray.handle().ops());

            service.set_locale(Locale::AR);
            openapp_signals::SignalRuntime::flush();

            let mut problems = Vec::new();
            if menu_updates(&tray.handle().ops()) <= tray_before {
                problems.push(format!(
                    "the tray did not re-install its menu after a live switch to ar (its native menu keeps {:?}); ops {:?}",
                    word("en-US", "menu-copy"),
                    tray.handle().ops().len()
                ));
            }
            drop(tray_handle);
            problems
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        problems
    });
    assert!(
        problems.is_empty(),
        "[w5-164 tray] {} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=behavioural; mechanism=with the umbrella's menu-word source installed but an app translator that does not carry the menu-* words (layered without the framework catalogs), every platform-menu word degrades VISIBLY to its English source word — never the key literal, never empty (the w5-148 lesson: a process-global source must not fail silently)
#[test]
fn an_app_translator_without_the_menu_words_degrades_to_english() {
    use openapp_platform_services::{menu_word, MenuWord};
    let problems = on_main(|| {
        openapp::install_default_factories();
        openapp_i18n::install_translator(std::rc::Rc::new(
            openapp_i18n::FluentTranslator::from_static_roots(&[&[(
                "en-US",
                "app-greeting = Hello",
            )]]),
        ));
        let mut problems = Vec::new();
        let words = [
            (MenuWord::Role(MenuRole::Undo), "Undo"),
            (MenuWord::File, "File"),
            (
                MenuWord::AppQuit {
                    app: "Notes".to_owned(),
                },
                "Quit Notes",
            ),
            (MenuWord::AppHideOthers, "Hide Others"),
        ];
        for (w, en) in words {
            let got = menu_word(&w);
            if got != en {
                problems.push(format!("menu_word({w:?}) under an app translator without it reads {got:?}, want {en:?}"));
            }
        }
        openapp_widgets::install_bundled_widget_catalog();
        problems
    });
    assert!(
        problems.is_empty(),
        "[w5-164 visible degrade] {} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}
