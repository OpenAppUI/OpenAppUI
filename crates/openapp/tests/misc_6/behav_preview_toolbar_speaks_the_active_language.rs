//! The `Preview` runner's own toolbar speaks the app's language.
//!
//! The toolbar's name, its Reset button and its three appearance buttons are
//! framework words: each has a `preview-*` key in every bundled language
//! (`openapp-widgets/i18n/<tag>/widgets.ftl`), and a preview that layers the
//! bundled catalogs names them in the active language, following a live
//! switch. The case names are the caller's own strings and stay as written.
#![forbid(unsafe_code)]

use std::path::PathBuf;

use openapp::{text, Locale, Preview, BUNDLED_WIDGET_CATALOGS};
use openapp_geo::Size;
use openapp_test_worker::on_main;

/// The bundled languages (the catalog directories of openapp-widgets).
const LANGUAGES: &[&str] = &["en-US", "ja", "ar", "de", "fr", "es", "it"];

/// Every word the preview toolbar shows or speaks, by catalog key.
const PREVIEW_KEYS: &[&str] = &[
    "preview-controls",
    "preview-reset-fixture",
    "preview-appearance-light",
    "preview-appearance-dark",
    "preview-appearance-system",
];

/// `key`'s value in the bundled `tag` catalog file (the oracle is the file).
fn catalog_word(tag: &str, key: &str) -> Option<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .join("openapp-widgets")
        .join("i18n")
        .join(tag)
        .join("widgets.ftl");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

// SEAM-TEST-TAXONOMY: cell=D9 × L2; kind=finding; mechanism=every preview toolbar word has its preview-* key, with a value, in every bundled language's framework catalog
#[test]
fn every_preview_word_has_a_key_in_every_bundled_language() {
    let mut missing = Vec::new();
    for tag in LANGUAGES {
        for key in PREVIEW_KEYS {
            if catalog_word(tag, key).is_none_or(|word| word.is_empty()) {
                missing.push(format!("{tag}: {key}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "{} preview word(s) have no catalog entry:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a mounted Preview names its toolbar, Reset button and appearance buttons with the active language's catalog words, re-named by a live locale switch, while the caller's case names stay as written
#[test]
fn the_preview_toolbar_is_named_in_the_active_language() {
    let problems = on_main(|| {
        let app = Preview::new("Ready", || (), |()| text("component"))
            .case("Failed", || ())
            .build()
            .translations(&[BUNDLED_WIDGET_CATALOGS]);
        let language = app.locale_service();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 900.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        h.env().set_system_locales(vec![Locale::EN_US]);

        let mut problems = Vec::new();
        for tag in LANGUAGES {
            let locale: Locale = tag
                .parse()
                .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"));
            language.set_locale(locale);
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
            let names: Vec<String> = h
                .ax_walk()
                .into_iter()
                .filter_map(|hit| hit.node.name)
                .collect();
            for key in PREVIEW_KEYS {
                let Some(word) = catalog_word(tag, key) else {
                    problems.push(format!("{tag}: the catalog has no `{key}`"));
                    continue;
                };
                if !names.contains(&word) {
                    problems.push(format!(
                        "{tag}: nothing in the preview is named {word:?} (`{key}`); names: {names:?}"
                    ));
                }
            }
            for case in ["Ready", "Failed"] {
                if !names.iter().any(|name| name == case) {
                    problems.push(format!(
                        "{tag}: the case button {case:?} is gone; names: {names:?}"
                    ));
                }
            }
        }
        problems
    });
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
